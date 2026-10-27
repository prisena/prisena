//! Retained catalog projections: fixed windows, no path or native engine calls.
use prisena_duckdb::{ObjectKind, PrimitiveType, TableView, TypeSupport};
use prisena_format_worker_runtime::AdapterFailure;
use prisena_model::document::{
    Block, BlockProvenance, BlockTool, Breadcrumb, DocumentOverviewV1,
    INSPECTION_DOCUMENT_SCHEMA_V1, InspectionDocumentV1, KeyValueRow, KeyValuesLayout, LinkTarget,
    MAX_LABEL_BYTES, OperationRef, OutlineNode, Page, PageDescriptor, TableColumn, Value,
    ValueKind,
};
use serde::{Deserialize, Serialize};
#[cfg(test)]
use serde_json::json;

use super::{DuckDbSession, WARNING};

pub(super) const WINDOW: usize = 16;
// A window has <=16 rows, <=8 cells, native identifiers <=1024 bytes and
// normalized fields <=4096 bytes. Sixfold JSON escaping, simultaneous source
// model/value/encoder buffers (including geometric spare capacity), page and
// fixed shell storage fit this prior managed-construction component. It does
// not price native C++ allocations or claim a process-wide bound.
pub(super) const WORKING_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "section", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum CatalogRequest {
    Schemas {
        #[serde(default)]
        offset: u32,
    },
    Tables {
        #[serde(default)]
        schema: Option<u32>,
        #[serde(default)]
        offset: u32,
    },
    Table {
        table: u32,
    },
    Columns {
        table: u32,
        #[serde(default)]
        offset: u32,
    },
    Constraints {
        table: u32,
        #[serde(default)]
        offset: u32,
    },
    Constraint {
        table: u32,
        constraint: u32,
        #[serde(default)]
        offset: u32,
    },
}
pub(super) fn label(value: &str) -> String {
    if value.len() <= MAX_LABEL_BYTES {
        return value.to_owned();
    }
    let mut end = MAX_LABEL_BYTES - '…'.len_utf8();
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &value[..end])
}
fn invalid() -> AdapterFailure {
    AdapterFailure::new("invalidWindow", "duckdb-catalog")
}
fn window(offset: u32, total: usize) -> Result<std::ops::Range<usize>, AdapterFailure> {
    let start = offset as usize;
    if !start.is_multiple_of(WINDOW) || (start >= total && !(start == 0 && total == 0)) {
        return Err(invalid());
    }
    Ok(start..(start + WINDOW).min(total))
}
fn operation(request: &CatalogRequest) -> Result<OperationRef, AdapterFailure> {
    Ok(OperationRef::with_request(
        "duckdb.catalog",
        serde_json::to_value(request).map_err(|_| invalid())?,
    ))
}
fn descriptor(
    id: String,
    title: String,
    request: CatalogRequest,
) -> Result<PageDescriptor, AdapterFailure> {
    Ok(PageDescriptor {
        id,
        title: title.clone(),
        icon: Some("schema".into()),
        kind: Some("DuckDB catalog".into()),
        breadcrumbs: vec![Breadcrumb::with_icon(title, "schema")],
        load: operation(&request)?,
    })
}
fn link(id: String, title: String, request: CatalogRequest) -> Result<Value, AdapterFailure> {
    Ok(Value::icon_link(
        title.clone(),
        LinkTarget::deferred(descriptor(id, title, request)?),
        "schema",
    ))
}
fn page(id: impl Into<String>, title: impl Into<String>, blocks: Vec<Block>) -> Page {
    let title = title.into();
    Page {
        id: id.into(),
        title: title.clone(),
        kind: Some("DuckDB catalog".into()),
        icon: Some("schema".into()),
        breadcrumbs: vec![Breadcrumb::with_icon(title, "schema")],
        tags: Vec::new(),
        actions: Vec::new(),
        blocks,
        load: None,
        detail: None,
    }
}
fn facts(title: &str, rows: Vec<KeyValueRow>) -> Block {
    Block::KeyValues {
        title: Some(title.into()),
        rows,
        layout: None,
        tool: None,
        icon: Some("schema".into()),
        tone: None,
        provenance: Some(BlockProvenance::DecoderNative),
    }
}
fn kv(label: &str, value: Value) -> KeyValueRow {
    KeyValueRow::new(label, value)
}
fn unavailable() -> Value {
    Value::absent("whole row count is not collected")
}
fn columns(specs: &[(&str, &str, ValueKind)]) -> Vec<TableColumn> {
    specs
        .iter()
        .map(|(id, label, kind)| TableColumn {
            id: (*id).into(),
            label: (*label).into(),
            kind: *kind,
            tone: None,
            level: None,
        })
        .collect()
}
fn table_block(
    title: &str,
    specs: &[(&str, &str, ValueKind)],
    rows: Vec<Vec<Value>>,
    offset: u32,
    total: usize,
    next: Option<CatalogRequest>,
    previous: Option<CatalogRequest>,
) -> Result<Block, AdapterFailure> {
    Ok(Block::Table {
        title: Some(title.into()),
        columns: columns(specs),
        rows,
        offset: Some(offset as u64),
        total: Some(total as u64),
        more: next.as_ref().map(operation).transpose()?,
        previous: previous.as_ref().map(operation).transpose()?,
        tool: None,
        icon: Some("schema".into()),
        tone: None,
        provenance: Some(BlockProvenance::DecoderNative),
    })
}
fn next(offset: u32, total: usize) -> Option<u32> {
    ((offset as usize + WINDOW) < total).then_some(offset + WINDOW as u32)
}
fn previous(offset: u32) -> Option<u32> {
    (offset > 0).then(|| offset - WINDOW as u32)
}
fn native_type(support: TypeSupport) -> Value {
    let text = match support {
        TypeSupport::Unsupported { native_type_id } => {
            return Value::code(format!(
                "Native C API type {native_type_id}; not normalized"
            ));
        }
        TypeSupport::Primitive(primitive) => match primitive {
            PrimitiveType::Null => "SQLNULL",
            PrimitiveType::Boolean => "BOOLEAN",
            PrimitiveType::Int8 => "TINYINT",
            PrimitiveType::Int16 => "SMALLINT",
            PrimitiveType::Int32 => "INTEGER",
            PrimitiveType::Int64 => "BIGINT",
            PrimitiveType::UInt8 => "UTINYINT",
            PrimitiveType::UInt16 => "USMALLINT",
            PrimitiveType::UInt32 => "UINTEGER",
            PrimitiveType::UInt64 => "UBIGINT",
            PrimitiveType::Float32 => "FLOAT",
            PrimitiveType::Float64 => "DOUBLE",
            PrimitiveType::Utf8 => "VARCHAR",
            PrimitiveType::Binary => "BLOB",
            PrimitiveType::Date32 => "DATE",
            PrimitiveType::Timestamp {
                unit: prisena_duckdb::TimestampUnit::Second,
                utc: false,
            } => "TIMESTAMP_S",
            PrimitiveType::Timestamp {
                unit: prisena_duckdb::TimestampUnit::Millisecond,
                utc: false,
            } => "TIMESTAMP_MS",
            PrimitiveType::Timestamp {
                unit: prisena_duckdb::TimestampUnit::Microsecond,
                utc: false,
            } => "TIMESTAMP",
            PrimitiveType::Timestamp {
                unit: prisena_duckdb::TimestampUnit::Nanosecond,
                utc: false,
            } => "TIMESTAMP_NS",
            PrimitiveType::Timestamp { utc: true, .. } => "TIMESTAMP WITH TIME ZONE",
        },
    };
    Value::code(text)
}
fn table<'a>(session: &'a DuckDbSession, ordinal: u32) -> Result<TableView<'a>, AdapterFailure> {
    let catalog = session.database.catalog();
    let id = catalog
        .tables()
        .nth(ordinal as usize)
        .ok_or_else(invalid)?
        .id();
    session.database.table(id).map_err(super::leaf_failure)
}

pub(super) fn open(
    session: &DuckDbSession,
    overview: &DocumentOverviewV1,
) -> Result<InspectionDocumentV1, AdapterFailure> {
    let catalog = session.database.catalog();
    let schemas = descriptor(
        "schemas".into(),
        "Schemas".into(),
        CatalogRequest::Schemas { offset: 0 },
    )?;
    let tables = descriptor(
        "tables".into(),
        "Tables and views".into(),
        CatalogRequest::Tables {
            schema: None,
            offset: 0,
        },
    )?;
    let mut metrics = facts(
        "Catalog coverage",
        vec![
            kv("Schemas", Value::count(catalog.schemas().len() as u64)),
            kv(
                "Base tables",
                Value::count(
                    catalog
                        .tables()
                        .filter(|t| t.kind() == ObjectKind::BaseTable)
                        .count() as u64,
                ),
            ),
            kv(
                "Views",
                Value::count(
                    catalog
                        .tables()
                        .filter(|t| t.kind() == ObjectKind::View)
                        .count() as u64,
                ),
            ),
            kv("Rows", unavailable()),
        ],
    );
    if let Block::KeyValues { layout, .. } = &mut metrics {
        *layout = Some(KeyValuesLayout::Metrics);
    }
    let properties = facts(
        "Source",
        vec![
            kv("Name", Value::text(&overview.source_name)),
            kv("Path", Value::path(&overview.source_path)),
            kv("Revision", Value::revision(&overview.source_revision)),
            kv("File size", Value::bytes(session.source.stamp().bytes)),
            kv(
                "Physical bytes read",
                Value::absent("native engine read volume is not measured"),
            ),
        ],
    )
    .with_tool(BlockTool::Properties);
    let overview_page = page(
        "overview",
        "DuckDB database",
        vec![
            metrics,
            facts(
                "Browse catalog",
                vec![
                    kv(
                        "Schemas",
                        link(
                            "schemas".into(),
                            "Schemas".into(),
                            CatalogRequest::Schemas { offset: 0 },
                        )?,
                    ),
                    kv(
                        "Relations",
                        link(
                            "tables".into(),
                            "Tables and views".into(),
                            CatalogRequest::Tables {
                                schema: None,
                                offset: 0,
                            },
                        )?,
                    ),
                ],
            ),
            properties,
            Block::Warnings {
                items: vec![WARNING.into()],
                scope: Some("Open".into()),
                tool: None,
                icon: None,
                tone: None,
                provenance: Some(BlockProvenance::DecoderNative),
            },
        ],
    );
    let deferred = |d: PageDescriptor| Page {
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
    };
    Ok(InspectionDocumentV1 {
        schema_version: INSPECTION_DOCUMENT_SCHEMA_V1.into(),
        title: "DuckDB database".into(),
        outline: vec![
            OutlineNode {
                id: "overview".into(),
                label: "Overview".into(),
                page_id: Some("overview".into()),
                ..Default::default()
            },
            OutlineNode {
                id: "schemas".into(),
                label: "Schemas".into(),
                page_id: Some("schemas".into()),
                count: Some(catalog.schemas().len() as u64),
                ..Default::default()
            },
            OutlineNode {
                id: "tables".into(),
                label: "Tables and views".into(),
                page_id: Some("tables".into()),
                count: Some(catalog.tables().len() as u64),
                ..Default::default()
            },
        ],
        pages: vec![overview_page, deferred(schemas), deferred(tables)],
    })
}

pub(super) fn project(
    session: &DuckDbSession,
    request: CatalogRequest,
) -> Result<Page, AdapterFailure> {
    match request {
        CatalogRequest::Schemas { offset } => {
            let catalog = session.database.catalog();
            let total = catalog.schemas().len();
            let range = window(offset, total)?;
            let mut rows = Vec::with_capacity(range.len());
            for (index, schema) in catalog
                .schemas()
                .enumerate()
                .skip(range.start)
                .take(range.len())
            {
                rows.push(vec![
                    link(
                        format!("schema-{index}"),
                        format!("Schema {}", index + 1),
                        CatalogRequest::Tables {
                            schema: Some(index as u32),
                            offset: 0,
                        },
                    )?,
                    Value::code(schema.name()),
                ]);
            }
            Ok(page(
                "schemas",
                "Schemas",
                vec![table_block(
                    "Admitted schemas",
                    &[
                        ("schema", "Schema", ValueKind::Link),
                        ("name", "Native name", ValueKind::Code),
                    ],
                    rows,
                    offset,
                    total,
                    next(offset, total).map(|offset| CatalogRequest::Schemas { offset }),
                    previous(offset).map(|offset| CatalogRequest::Schemas { offset }),
                )?],
            ))
        }
        CatalogRequest::Tables { schema, offset } => {
            let catalog = session.database.catalog();
            let schema_name = schema
                .map(|index| {
                    catalog
                        .schemas()
                        .nth(index as usize)
                        .map(|s| s.name().to_owned())
                        .ok_or_else(invalid)
                })
                .transpose()?;
            let selected = || {
                catalog
                    .tables()
                    .enumerate()
                    .filter(|(_, t)| schema_name.as_deref().is_none_or(|name| t.schema() == name))
            };
            let total = selected().count();
            let range = window(offset, total)?;
            let mut rows = Vec::with_capacity(range.len());
            for (index, relation) in selected().skip(range.start).take(range.len()) {
                rows.push(vec![
                    link(
                        format!("table-{index}"),
                        format!("Relation {}", index + 1),
                        CatalogRequest::Table {
                            table: index as u32,
                        },
                    )?,
                    Value::code(relation.schema()),
                    Value::code(relation.name()),
                    Value::text(if relation.kind() == ObjectKind::View {
                        "View"
                    } else {
                        "Base table"
                    }),
                    if relation.kind() == ObjectKind::View {
                        Value::absent("view columns are not bound")
                    } else {
                        Value::count(relation.columns().len() as u64)
                    },
                    unavailable(),
                ]);
            }
            let id = schema.map_or_else(|| "tables".into(), |i| format!("schema-{i}"));
            let mut blocks = Vec::new();
            if let Some(name) = &schema_name {
                blocks.push(facts("Schema", vec![kv("Native name", Value::code(name))]));
            }
            blocks.push(table_block(
                "Admitted relations",
                &[
                    ("relation", "Relation", ValueKind::Link),
                    ("schema", "Schema", ValueKind::Code),
                    ("name", "Native name", ValueKind::Code),
                    ("kind", "Kind", ValueKind::Text),
                    ("columns", "Columns", ValueKind::Number),
                    ("rows", "Rows", ValueKind::Number),
                ],
                rows,
                offset,
                total,
                next(offset, total).map(|offset| CatalogRequest::Tables { schema, offset }),
                previous(offset).map(|offset| CatalogRequest::Tables { schema, offset }),
            )?);
            Ok(page(
                id,
                schema.map_or_else(
                    || "Tables and views".into(),
                    |i| format!("Schema {}", i + 1),
                ),
                blocks,
            ))
        }
        CatalogRequest::Table { table: ordinal } => {
            let relation = table(session, ordinal)?;
            let mut blocks = vec![facts(
                "Relation",
                vec![
                    kv("Schema", Value::code(relation.schema())),
                    kv("Native name", Value::code(relation.name())),
                    kv(
                        "Kind",
                        Value::text(if relation.kind() == ObjectKind::View {
                            "View"
                        } else {
                            "Base table"
                        }),
                    ),
                    kv("Rows", unavailable()),
                    kv(
                        "Row availability",
                        Value::text(match relation.row_availability() {
                            prisena_duckdb::RowAvailability::Available => {
                                "Stored values are available to bounded Preview and read-only Query"
                            }
                            prisena_duckdb::RowAvailability::View => "View binding is unavailable",
                            prisena_duckdb::RowAvailability::GeneratedColumn => {
                                "Generated expressions are not executed"
                            }
                            prisena_duckdb::RowAvailability::UnsupportedType => {
                                "A column type is unsupported for row reads"
                            }
                            prisena_duckdb::RowAvailability::ReaderNotImplemented => {
                                "Row reads are not implemented in this stage"
                            }
                        }),
                    ),
                ],
            ).with_tool(BlockTool::Properties)];
            if relation.kind() == ObjectKind::BaseTable {
                blocks.push(facts(
                    "Declared metadata",
                    vec![
                        kv(
                            "Columns",
                            link(
                                format!("table-{ordinal}-columns"),
                                "Columns".into(),
                                CatalogRequest::Columns {
                                    table: ordinal,
                                    offset: 0,
                                },
                            )?,
                        ),
                        kv(
                            "Constraints",
                            link(
                                format!("table-{ordinal}-constraints"),
                                "Declared constraints".into(),
                                CatalogRequest::Constraints {
                                    table: ordinal,
                                    offset: 0,
                                },
                            )?,
                        ),
                    ],
                ));
            } else {
                blocks.push(facts(
                    "Unavailable metadata",
                    vec![kv(
                        "Columns and constraints",
                        Value::absent("view binding is not admitted"),
                    )],
                ));
            }
            let preview = if super::query_catalog::eligible_table(&relation)? {
                let operation = OperationRef::with_request(
                    "duckdb.preview",
                    serde_json::to_value(super::preview::PreviewRequest { table: ordinal })
                        .map_err(|_| invalid())?,
                );
                blocks.push(Block::Rows {
                    title: Some("Stored rows".into()),
                    operation: operation.clone(),
                    columns_hint: None,
                    tool: Some(BlockTool::Preview),
                    icon: Some("preview".into()),
                    tone: None,
                    provenance: None,
                });
                Some(operation)
            } else {
                None
            };
            let mut result = page(
                format!("table-{ordinal}"),
                format!("Relation {}", ordinal + 1),
                blocks,
            );
            if let Some(operation) = preview {
                result.actions.push(Value::icon_link(
                    "Preview data",
                    LinkTarget::rows(operation),
                    "preview",
                ));
            }
            Ok(result)
        }
        CatalogRequest::Columns {
            table: ordinal,
            offset,
        } => {
            let relation = table(session, ordinal)?;
            if relation.kind() != ObjectKind::BaseTable {
                return Err(invalid());
            }
            let total = relation.columns().len();
            let range = window(offset, total)?;
            let rows = relation
                .columns()
                .enumerate()
                .skip(range.start)
                .take(range.len())
                .map(|(index, column)| {
                    vec![
                        Value::count(index as u64 + 1),
                        Value::code(column.name()),
                        native_type(column.support()),
                        Value::boolean(column.generated()),
                        Value::boolean(column.has_default()),
                    ]
                })
                .collect();
            Ok(page(
                format!("table-{ordinal}-columns"),
                "Columns",
                vec![
                    facts(
                        "Relation",
                        vec![
                            kv("Schema", Value::code(relation.schema())),
                            kv("Native name", Value::code(relation.name())),
                        ],
                    ),
                    table_block(
                        "Native column declarations",
                        &[
                            ("ordinal", "Ordinal", ValueKind::Number),
                            ("name", "Native name", ValueKind::Code),
                            ("type", "C API type", ValueKind::Code),
                            ("generated", "Generated", ValueKind::Boolean),
                            ("default", "Has default expression", ValueKind::Boolean),
                        ],
                        rows,
                        offset,
                        total,
                        next(offset, total).map(|offset| CatalogRequest::Columns {
                            table: ordinal,
                            offset,
                        }),
                        previous(offset).map(|offset| CatalogRequest::Columns {
                            table: ordinal,
                            offset,
                        }),
                    )?,
                ],
            ))
        }
        CatalogRequest::Constraints { table, offset } => constraints(session, table, offset),
        CatalogRequest::Constraint {
            table,
            constraint: index,
            offset,
        } => constraint(session, table, index, offset),
    }
}

fn constraint_kind(kind: prisena_duckdb::ConstraintKind) -> &'static str {
    use prisena_duckdb::ConstraintKind;
    match kind {
        ConstraintKind::NotNull => "NOT NULL",
        ConstraintKind::Unique => "UNIQUE",
        ConstraintKind::PrimaryKey => "PRIMARY KEY",
        ConstraintKind::ForeignKey => "FOREIGN KEY",
        ConstraintKind::Check => "CHECK",
    }
}
fn optional_identifier(value: Option<&str>, applicable: bool) -> Value {
    value.map_or_else(
        || {
            Value::absent(if applicable {
                "not collected in normalized catalog metadata"
            } else {
                "not applicable"
            })
        },
        Value::code,
    )
}
fn constraints(session: &DuckDbSession, ordinal: u32, offset: u32) -> Result<Page, AdapterFailure> {
    let relation = table(session, ordinal)?;
    if !relation.constraints_collected() {
        return Err(invalid());
    }
    let total = relation.constraints().len();
    let range = window(offset, total)?;
    let mut rows = Vec::with_capacity(range.len());
    for (index, declaration) in relation
        .constraints()
        .enumerate()
        .skip(range.start)
        .take(range.len())
    {
        rows.push(vec![
            link(
                format!("table-{ordinal}-constraint-{index}"),
                format!("Constraint {}", index + 1),
                CatalogRequest::Constraint {
                    table: ordinal,
                    constraint: index as u32,
                    offset: 0,
                },
            )?,
            Value::text(constraint_kind(declaration.kind())),
            if declaration.columns_complete() {
                Value::count(declaration.columns().len() as u64)
            } else {
                Value::absent("CHECK associations are not bound")
            },
            optional_identifier(
                declaration.foreign_schema(),
                declaration.kind() == prisena_duckdb::ConstraintKind::ForeignKey,
            ),
            optional_identifier(
                declaration.foreign_table(),
                declaration.kind() == prisena_duckdb::ConstraintKind::ForeignKey,
            ),
        ]);
    }
    Ok(page(
        format!("table-{ordinal}-constraints"),
        "Declared constraints",
        vec![
            facts(
                "Relation",
                vec![
                    kv("Schema", Value::code(relation.schema())),
                    kv("Native name", Value::code(relation.name())),
                    kv(
                        "Coverage",
                        Value::text(
                            "Normalized parsed catalog declarations; data validity is not tested",
                        ),
                    ),
                ],
            ),
            table_block(
                "Declared constraint groups",
                &[
                    ("constraint", "Constraint", ValueKind::Link),
                    ("kind", "Kind", ValueKind::Text),
                    ("columns", "Associated columns", ValueKind::Number),
                    ("referenceSchema", "Referenced schema", ValueKind::Code),
                    ("referenceTable", "Referenced table", ValueKind::Code),
                ],
                rows,
                offset,
                total,
                next(offset, total).map(|offset| CatalogRequest::Constraints {
                    table: ordinal,
                    offset,
                }),
                previous(offset).map(|offset| CatalogRequest::Constraints {
                    table: ordinal,
                    offset,
                }),
            )?,
        ],
    ))
}
fn normalized(text: &str) -> Block {
    let representable = text
        .chars()
        .all(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'));
    Block::Code {
        title: Some(
            if representable {
                "Normalized declaration"
            } else {
                "Normalized declaration · UTF-8 hex"
            }
            .into(),
        ),
        language: if representable { "sql" } else { "text" }.into(),
        text: if representable {
            text.to_owned()
        } else {
            prisena_model::document::hex_of(text.as_bytes())
        },
        tool: None,
        icon: Some("schema".into()),
        tone: None,
        provenance: Some(BlockProvenance::DecoderNative),
    }
}
fn constraint(
    session: &DuckDbSession,
    ordinal: u32,
    index: u32,
    offset: u32,
) -> Result<Page, AdapterFailure> {
    let relation = table(session, ordinal)?;
    if !relation.constraints_collected() {
        return Err(invalid());
    }
    let declaration = relation
        .constraints()
        .nth(index as usize)
        .ok_or_else(invalid)?;
    let mut blocks = vec![
        facts(
            "Declared constraint",
            vec![
                kv("Kind", Value::text(constraint_kind(declaration.kind()))),
                kv("Schema", Value::code(relation.schema())),
                kv("Native table", Value::code(relation.name())),
                kv(
                    "Referenced schema",
                    optional_identifier(
                        declaration.foreign_schema(),
                        declaration.kind() == prisena_duckdb::ConstraintKind::ForeignKey,
                    ),
                ),
                kv(
                    "Referenced table",
                    optional_identifier(
                        declaration.foreign_table(),
                        declaration.kind() == prisena_duckdb::ConstraintKind::ForeignKey,
                    ),
                ),
                kv("Data validity", Value::absent("not evaluated or verified")),
            ],
        ),
        normalized(declaration.normalized_text()),
    ];
    if declaration.columns_complete() {
        let total = declaration.columns().len();
        let range = window(offset, total)?;
        let mut rows = Vec::with_capacity(range.len());
        for (position, name) in declaration
            .columns()
            .enumerate()
            .skip(range.start)
            .take(range.len())
        {
            let reference = if declaration.foreign_table().is_none() {
                Value::absent("not applicable")
            } else if !declaration.foreign_columns_known() {
                Value::absent("referenced column names are not collected")
            } else {
                declaration
                    .foreign_columns()
                    .nth(position)
                    .map(Value::code)
                    .ok_or_else(invalid)?
            };
            rows.push(vec![
                Value::count(position as u64 + 1),
                Value::code(name),
                reference,
            ]);
        }
        blocks.push(table_block(
            "One ordered association group",
            &[
                ("position", "Position", ValueKind::Number),
                ("column", "Native column", ValueKind::Code),
                ("reference", "Referenced column", ValueKind::Code),
            ],
            rows,
            offset,
            total,
            next(offset, total).map(|offset| CatalogRequest::Constraint {
                table: ordinal,
                constraint: index,
                offset,
            }),
            previous(offset).map(|offset| CatalogRequest::Constraint {
                table: ordinal,
                constraint: index,
                offset,
            }),
        )?);
    } else {
        if offset != 0 {
            return Err(invalid());
        }
        blocks.push(facts(
            "Association coverage",
            vec![kv(
                "Columns",
                Value::absent(
                    "parsed CHECK expression retained; column associations are not bound",
                ),
            )],
        ));
    }
    Ok(page(
        format!("table-{ordinal}-constraint-{index}"),
        format!("Constraint {}", index + 1),
        blocks,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_and_labels_are_bounded_without_turning_names_into_ids() {
        assert_eq!(window(0, 0).unwrap(), 0..0);
        assert_eq!(window(16, 17).unwrap(), 16..17);
        assert!(window(1, 17).is_err());
        assert!(window(32, 17).is_err());
        let value = "β".repeat(512);
        let short = label(&value);
        assert!(short.len() <= 256);
        assert!(short.ends_with('…'));
        assert_eq!(label("schema.\"literal"), "schema.\"literal");
    }
    #[test]
    fn private_routes_are_closed_and_never_accept_source_or_sql() {
        assert!(
            serde_json::from_value::<CatalogRequest>(
                json!({"section":"table","table":0,"sql":"SELECT 1"})
            )
            .is_err()
        );
        assert!(
            serde_json::from_value::<CatalogRequest>(json!({"section":"tables","path":"/tmp/db"}))
                .is_err()
        );
        let request = CatalogRequest::Columns {
            table: 255,
            offset: 48,
        };
        let operation = operation(&request).unwrap();
        assert_eq!(operation.function_id, "duckdb.catalog");
    }
}
