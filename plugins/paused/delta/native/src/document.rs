//! Pure retained projections of bounded Delta base-state and JSON-tail replay. No source I/O.

use std::collections::BTreeSet;

use super::log_version::LogVersion;

use prisena_delta::{DeltaFile, DeltaInspection};
use prisena_format_worker_runtime::AdapterFailure;
use prisena_model::DataTypeFamily;
use prisena_model::document::{
    Block, BlockProvenance, BlockTool, Breadcrumb, DetailPart, DocumentOverviewV1,
    InspectionDocumentV1, KeyValueRow, KeyValuesLayout, LinkTarget, MAX_CODE_BYTES,
    MAX_EXACT_INTEGER, MAX_KEY_VALUE_ROWS, MAX_LABEL_BYTES, MAX_TEXT_BYTES, OperationRef,
    OutlineNode, Page, PageDescriptor, TableColumn, TreeTableExpansion, TreeTableRow, TypeLayer,
    Value, ValueKind,
};
use prisena_plugin_sdk::document_support::{open_caveats, source_title};
use serde_json::{Value as Json, json};

mod checkpoint;
mod source_bytes;
mod state;
mod value;
pub(super) use checkpoint::{CheckpointRequest, checkpoint};
pub(super) use source_bytes::{BytesRequest, bytes};
pub(super) use state::{StateRequest, state};
pub(super) use value::{ValueRequest, value};

const WINDOW: usize = 100;
const TARGET: &str = "deltaTable";
/// A card's mark until its page names the concept it is about.
const CARD: &str = "folder";
const FILE: &str = "dataFile";
const DATA_FILE: &str = "tableDataFile";
const HISTORY: &str = "tableHistory";
const COMMIT: &str = "tableCommit";
const TOMBSTONE: &str = "tombstone";
const SCHEMA: &str = "schema";

#[track_caller]
fn failure(subject: &'static str) -> AdapterFailure {
    AdapterFailure::new("invalidWindow", subject)
}

#[track_caller]
fn captured_utf8_failure(subject: &'static str, cause: std::str::Utf8Error) -> AdapterFailure {
    let explanation = if cause.error_len().is_some() {
        "The captured Delta JSON contains invalid UTF-8"
    } else {
        "The captured Delta JSON ends inside a UTF-8 character"
    };
    failure(subject).with_static_developer_detail(explanation)
}

fn operation(function: &str, request: Json) -> OperationRef {
    OperationRef::with_request(format!("delta.{function}"), request)
}
fn key(label: &str, value: Value) -> KeyValueRow {
    KeyValueRow::new(label, value)
}
fn cell(text: &str) -> Value {
    if text.len() > MAX_TEXT_BYTES {
        Value::absent("long value retained; read the complete value or captured source")
    } else if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        Value::absent("escaped value retained; read the complete value or captured source")
    } else {
        Value::text(text)
    }
}
fn byte_value(value: u64) -> Value {
    if value <= MAX_EXACT_INTEGER {
        Value::bytes(value)
    } else {
        Value::text(format!("{value} bytes"))
    }
}
fn byte_cell(value: u64) -> Value {
    if value <= MAX_EXACT_INTEGER {
        Value::bytes(value)
    } else {
        Value::absent("exact declared size retained in detail and captured source")
    }
}
fn number_cell(value: u64) -> Value {
    if value <= MAX_EXACT_INTEGER {
        Value::count(value)
    } else {
        Value::absent("exact integer retained in detail or captured source")
    }
}
fn exact_integer(value: u64) -> Value {
    if value <= MAX_EXACT_INTEGER {
        Value::count(value)
    } else {
        Value::text(value.to_string())
    }
}
/// A declared Delta type's Data Type family, by its type root.
pub(super) fn type_family(declared: &str) -> DataTypeFamily {
    let root = declared
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .next()
        .unwrap_or_default();
    match root {
        "byte" | "short" | "integer" | "long" | "float" | "double" | "decimal" => {
            DataTypeFamily::Number
        }
        "string" => DataTypeFamily::Text,
        "boolean" => DataTypeFamily::Boolean,
        "date" | "timestamp" | "timestamp_ntz" => DataTypeFamily::Temporal,
        "binary" => DataTypeFamily::Binary,
        "struct" | "array" | "map" => DataTypeFamily::Nested,
        _ => DataTypeFamily::Other,
    }
}
/// A declared Delta type beside its Data Type family mark.
fn type_value(declared: &str) -> Value {
    let Value::Text { value, .. } = cell(declared) else {
        return cell(declared);
    };
    let family = type_family(&value);
    Value::data_type(value, family, TypeLayer::Logical)
}
fn timestamp(value: Option<i64>) -> Value {
    match value {
        Some(millis) => match chrono::DateTime::<chrono::Utc>::from_timestamp_millis(millis) {
            Some(time) => {
                Value::timestamp(time.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
            }
            None => Value::absent("timestamp outside renderer range; see captured source"),
        },
        None => Value::absent("not declared"),
    }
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
fn facts(title: &str, rows: Vec<KeyValueRow>, metrics: bool, provenance: BlockProvenance) -> Block {
    Block::KeyValues {
        title: Some(title.into()),
        rows,
        layout: metrics.then_some(KeyValuesLayout::Metrics),
        tool: None,
        icon: Some(CARD.into()),
        tone: None,
        provenance: Some(provenance),
    }
}
fn properties(title: &str, rows: Vec<KeyValueRow>, provenance: BlockProvenance) -> Block {
    let mut block = facts(title, rows, false, provenance);
    if let Block::KeyValues { tool, .. } = &mut block {
        *tool = Some(BlockTool::Properties);
    }
    block
}
fn warning(message: &str, scope: &str) -> Block {
    Block::Warnings {
        items: vec![message.into()],
        scope: Some(scope.into()),
        tool: None,
        icon: None,
        tone: None,
        provenance: None,
    }
}
fn page(id: impl Into<String>, title: impl Into<String>, icon: &str, blocks: Vec<Block>) -> Page {
    let title = title.into();
    Page {
        id: id.into(),
        title: title.clone(),
        kind: Some(title.clone()),
        icon: Some(icon.into()),
        breadcrumbs: vec![Breadcrumb::with_icon(title, icon)],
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
    icon: &str,
    function: &str,
    request: Json,
) -> PageDescriptor {
    let title = title.into();
    PageDescriptor {
        id: id.into(),
        title: title.clone(),
        kind: Some(title.clone()),
        icon: Some(icon.into()),
        breadcrumbs: vec![Breadcrumb::with_icon(title, icon)],
        load: operation(function, request),
    }
}
/// A page about one concept draws its cards in that concept's mark: the
/// table's on the landing page, a data file's or a tombstone's on theirs.
fn draw_cards(page: &mut Page, icon: &str) {
    for block in &mut page.blocks {
        if let Block::KeyValues {
            icon: Some(card), ..
        } = block
            && card == CARD
        {
            *card = icon.into();
        }
    }
}
/// A page takes the kind and trail its descriptor states, so a link and the
/// page it opens agree.
fn adopt(page: &mut Page, descriptor: PageDescriptor) {
    page.kind = descriptor.kind;
    page.breadcrumbs = descriptor.breadcrumbs;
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
fn raw_descriptor(
    i: &DeltaInspection,
    section: &str,
    offset: usize,
    file: Option<u32>,
    version: Option<u64>,
) -> PageDescriptor {
    let subject = match (section, file, version) {
        ("schema", _, _) => "Declared schemaString".to_owned(),
        ("log", _, Some(version)) => format!("JSON log Version {version}"),
        // The window's title adds its byte, which must still fit a label.
        ("stats", Some(file), _) => {
            let subject = format!("{} stats string", file_title(i, file));
            if subject.len() + format!(" · byte {offset}").len() <= MAX_LABEL_BYTES {
                subject
            } else {
                format!("File #{file} stats string")
            }
        }
        _ => "Source JSON".to_owned(),
    };
    let mut d = descriptor(
        format!(
            "raw-{section}-{}-{offset}",
            version
                .or(file.map(u64::from))
                .map_or_else(|| "current".into(), |v| v.to_string())
        ),
        format!("{subject} · byte {offset}"),
        FILE,
        "raw",
        json!({"section":section,"offset":offset,"file":file,"version":version.map(LogVersion::from)}),
    );
    // A window sits under the page whose source it reads.
    let mut trail = match (section, file) {
        ("schema", _) => vec![Breadcrumb::with_icon("Schema", SCHEMA)],
        ("stats", Some(file)) => file_trail(i, file),
        _ => vec![Breadcrumb::with_icon("History", HISTORY)],
    };
    trail.push(Breadcrumb::with_icon(d.title.clone(), FILE));
    d.kind = Some("Captured source".into());
    d.breadcrumbs = trail;
    d
}
/// A name as a title, if a label holds it: nonempty, within the label bound
/// and free of control characters.
pub(super) fn named(name: &str) -> Option<&str> {
    (!name.is_empty() && name.len() <= MAX_LABEL_BYTES && !name.chars().any(char::is_control))
        .then_some(name)
}
/// A path's file name: its last component.
pub(super) fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
/// An active data file's title (D22): its file name, or its ordinal when
/// the name is no label. The Files listing, its Outline rows, the file's
/// trails and a footer's way back all title it so.
pub(super) fn file_title(i: &DeltaInspection, ordinal: u32) -> String {
    i.active_files
        .get(ordinal as usize)
        .and_then(|file| named(file_name(&file.relative_path)))
        .map_or_else(|| format!("File #{ordinal}"), str::to_owned)
}
/// A title of something the file holds, such as its declared values: the
/// file's title and `suffix`, or its ordinal and `suffix` when the name
/// leaves no room in a label.
pub(super) fn suffixed(i: &DeltaInspection, ordinal: u32, suffix: &str) -> String {
    let title = format!("{} {suffix}", file_title(i, ordinal));
    if title.len() <= MAX_LABEL_BYTES {
        title
    } else {
        format!("File #{ordinal} {suffix}")
    }
}
fn file_descriptor(i: &DeltaInspection, ordinal: u32) -> PageDescriptor {
    let mut d = descriptor(
        format!("file-{ordinal}"),
        file_title(i, ordinal),
        DATA_FILE,
        "files",
        json!({"file":ordinal}),
    );
    d.kind = Some("Data file".into());
    d.breadcrumbs = file_trail(i, ordinal);
    d
}
/// A data file's trail: the Files listing, then the file itself.
fn file_trail(i: &DeltaInspection, ordinal: u32) -> Vec<Breadcrumb> {
    vec![
        Breadcrumb::with_icon("Files", DATA_FILE),
        Breadcrumb::with_icon(file_title(i, ordinal), DATA_FILE),
    ]
}
fn start(offset: u32, total: usize, subject: &'static str) -> Result<usize, AdapterFailure> {
    let offset = offset as usize;
    if offset > total || (offset == total && total != 0) {
        Err(failure(subject))
    } else {
        Ok(offset)
    }
}
fn table(
    title: &str,
    icon: &str,
    columns: Vec<TableColumn>,
    rows: Vec<Vec<Value>>,
    offset: usize,
    total: usize,
    function: &str,
) -> Block {
    let next = offset + rows.len();
    Block::Table {
        title: Some(title.into()),
        columns,
        rows,
        offset: Some(offset as u64),
        total: Some(total as u64),
        more: (next < total).then(|| operation(function, json!({"offset":next}))),
        previous: (offset > 0)
            .then(|| operation(function, json!({"offset":offset.saturating_sub(WINDOW)}))),
        tool: None,
        icon: Some(icon.into()),
        tone: None,
        provenance: Some(BlockProvenance::SourceArtifact),
    }
}
/// A page's picture (ADR-0177): one reading across its subject's parts, as
/// bars, or as a series for a long run of like parts.
fn picture(title: &str, icon: &str, layout: KeyValuesLayout, rows: Vec<KeyValueRow>) -> Block {
    Block::KeyValues {
        title: Some(title.into()),
        rows,
        layout: Some(layout),
        tool: None,
        icon: Some(icon.into()),
        tone: None,
        provenance: None,
    }
}
/// The parts the model admits as bars: each part its own bar while they fit,
/// else consecutive runs of parts, each bar the run's mean, so a long table
/// keeps one bounded picture of all of it.
fn bars<T>(
    parts: &[T],
    one: impl Fn(usize, &T) -> KeyValueRow,
    reading: impl Fn(&T) -> u64,
    run: impl Fn(usize, usize, u64) -> KeyValueRow,
) -> Vec<KeyValueRow> {
    if parts.len() <= MAX_KEY_VALUE_ROWS {
        return parts
            .iter()
            .enumerate()
            .map(|(n, part)| one(n, part))
            .collect();
    }
    let size = parts.len().div_ceil(MAX_KEY_VALUE_ROWS);
    parts
        .chunks(size)
        .enumerate()
        .map(|(chunk, members)| {
            let count = members.len() as u128;
            let sum = members
                .iter()
                .map(|part| u128::from(reading(part)))
                .sum::<u128>();
            let mean = u64::try_from((sum + count / 2) / count).unwrap_or(u64::MAX);
            let first = chunk * size;
            run(first, first + members.len() - 1, mean)
        })
        .collect()
}
/// A run's caption: how many parts its mean is taken over.
fn mean_of(count: usize, noun: &str) -> Vec<DetailPart> {
    vec![
        DetailPart::text("mean of "),
        DetailPart::number(count as f64),
        DetailPart::text(format!(" {noun}")),
    ]
}
/// The landing page's picture: each active Add's declared size, opening its
/// file. A few files are bars; a long run of them is a series.
fn file_sizes(i: &DeltaInspection) -> Block {
    const TITLE: &str = "Declared bytes per data file";
    if i.active_files.is_empty() {
        return facts(
            TITLE,
            vec![key(
                "Data files",
                Value::absent("The table version has no active data files"),
            )],
            false,
            BlockProvenance::DecoderNative,
        );
    }
    let layout = if i.active_files.len() <= 16 {
        KeyValuesLayout::Bars
    } else {
        KeyValuesLayout::Series
    };
    let rows = bars(
        &i.active_files,
        |n, f| {
            let row = KeyValueRow::new(format!("File #{n}"), byte_cell(f.size))
                .with_icon(DATA_FILE)
                .with_link(LinkTarget::deferred(file_descriptor(i, n as u32)));
            match f.relative_path.rsplit('/').next() {
                Some(name) if name.len() <= 128 => row.with_detail(name),
                _ => row,
            }
        },
        |f| f.size,
        |first, last, mean| {
            KeyValueRow::new(format!("Files #{first}–#{last}"), byte_cell(mean))
                .with_icon(DATA_FILE)
                .with_detail_parts(mean_of(last - first + 1, "files"))
        },
    );
    picture(TITLE, DATA_FILE, layout, rows)
}
/// The Schema page's picture: the top-level fields of each Data Type
/// family, in the families' own order; none for a schema without fields.
fn field_families(i: &DeltaInspection) -> Option<Block> {
    let mut counts = [0u64; DataTypeFamily::ALL.len()];
    for node in i
        .metadata
        .schema
        .nodes
        .iter()
        .filter(|n| n.parent == Some(0))
    {
        let family = type_family(&node.data_type);
        if let Some(n) = DataTypeFamily::ALL.iter().position(|f| *f == family) {
            counts[n] += 1;
        }
    }
    let rows = DataTypeFamily::ALL
        .iter()
        .zip(counts)
        .filter(|(_, n)| *n > 0)
        .map(|(family, n)| {
            let name = family.as_str();
            let mut label = name[..1].to_ascii_uppercase();
            label.push_str(&name[1..]);
            KeyValueRow::new(label, Value::count(n)).with_icon(SCHEMA)
        })
        .collect::<Vec<_>>();
    (!rows.is_empty()).then(|| {
        picture(
            "Top-level fields per type family",
            SCHEMA,
            KeyValuesLayout::Bars,
            rows,
        )
    })
}
/// The History page's picture: the actions each captured JSON commit
/// declares, in version order, each opening that commit's JSON.
fn commit_actions(i: &DeltaInspection) -> Option<Block> {
    (!i.history.is_empty()).then(|| {
        let rows = bars(
            &i.history,
            |_, c| {
                KeyValueRow::new(
                    format!("Version {}", c.version),
                    Value::count(c.actions.len() as u64),
                )
                .with_icon(COMMIT)
                .with_detail_parts(vec![
                    DetailPart::number(c.counts.add as f64),
                    DetailPart::text(" add · "),
                    DetailPart::number(c.counts.remove as f64),
                    DetailPart::text(" remove"),
                ])
                .with_link(LinkTarget::deferred(raw_descriptor(
                    i,
                    "log",
                    0,
                    None,
                    Some(c.version),
                )))
            },
            |c| c.actions.len() as u64,
            |first, last, mean| {
                let (from, to) = (i.history[first].version, i.history[last].version);
                KeyValueRow::new(format!("Versions {from}–{to}"), Value::count(mean))
                    .with_icon(COMMIT)
                    .with_detail_parts(mean_of(last - first + 1, "commits"))
            },
        );
        picture("Actions per version", COMMIT, KeyValuesLayout::Series, rows)
    })
}
fn latest_action(i: &DeltaInspection, metadata: bool) -> Option<u64> {
    i.history
        .iter()
        .filter(|c| {
            if metadata {
                c.counts.metadata > 0
            } else {
                c.counts.protocol > 0
            }
        })
        .map(|c| c.version)
        .max()
}
fn add_log_action(i: &DeltaInspection, page: &mut Page, version: Option<u64>) {
    if let Some(version) = version {
        page.actions
            .push(link(raw_descriptor(i, "log", 0, None, Some(version))));
    }
}

/// The active Adds' declared sizes; one past the exact range leaves the
/// whole unstated rather than rounded.
fn declared_bytes(i: &DeltaInspection) -> Option<u64> {
    i.active_files
        .iter()
        .try_fold(0u64, |sum, f| sum.checked_add(f.size))
        .filter(|sum| *sum <= MAX_EXACT_INTEGER)
}

pub(super) fn open(i: &DeltaInspection, overview: &DocumentOverviewV1) -> InspectionDocumentV1 {
    let log_bytes = i.captured_logs.iter().map(|l| l.bytes.len() as u64).sum();
    let declared = declared_bytes(i);
    let nodes = &i.metadata.schema.nodes;
    let fields = nodes.iter().filter(|node| node.parent == Some(0)).count();
    let replay = match &i.recipe.base {
        Some(base) => format!(
            "Checkpoint {} and {} JSON commits",
            base.version,
            i.captured_logs.len()
        ),
        None => format!("{} JSON commits replayed", i.captured_logs.len()),
    };
    let mut landing = page(
        "overview",
        "Overview",
        TARGET,
        vec![
            facts(
                "Table",
                vec![
                    key(
                        "Version",
                        Value::link(i.version.to_string(), LinkTarget::page("history")),
                    )
                    .with_icon(COMMIT)
                    .with_detail(replay),
                    key(
                        "Data files",
                        Value::link(i.active_files.len().to_string(), LinkTarget::page("files")),
                    )
                    .with_icon(DATA_FILE)
                    .with_detail(format!("{} tombstoned", i.tombstones.len())),
                    key(
                        "Declared data bytes",
                        declared.map_or_else(
                            || Value::absent("A declared size is past the exact range"),
                            Value::bytes,
                        ),
                    )
                    .with_icon(DATA_FILE)
                    .with_detail("Of the active Adds"),
                    key(
                        "Schema fields",
                        Value::link(fields.to_string(), LinkTarget::page("schema")),
                    )
                    .with_icon(SCHEMA)
                    .with_detail(format!(
                        "of {} declared nodes",
                        nodes.len().saturating_sub(1)
                    )),
                ],
                true,
                BlockProvenance::DecoderNative,
            ),
            file_sizes(i),
            properties(
                "Source",
                vec![
                    key("Root path", Value::path(&overview.source_path)).trace(),
                    key("Revision", Value::revision(&overview.source_revision)).trace(),
                ],
                BlockProvenance::ObservedRead,
            ),
            properties(
                "Declared table",
                vec![
                    key("Table ID", cell(&i.metadata.id)).lead(),
                    key(
                        "Name",
                        i.metadata
                            .name
                            .as_deref()
                            .map_or_else(|| Value::absent("not declared"), cell),
                    ),
                    key("Format provider", cell(&i.metadata.format_provider)),
                ],
                BlockProvenance::SourceArtifact,
            ),
            properties(
                "Open account",
                vec![
                    key("JSON commits", Value::count(i.captured_logs.len() as u64)),
                    key("Captured log bytes", byte_value(log_bytes)),
                    key(
                        "Retained allowance",
                        byte_value(i.retained_bytes_upper_bound),
                    ),
                    key(
                        "Peak working allowance",
                        byte_value(i.peak_working_bytes_upper_bound),
                    ),
                ],
                BlockProvenance::DecoderNative,
            ),
            properties(
                "Measured reads",
                vec![key(
                    "Metadata source bytes read",
                    byte_value(i.metadata_source_bytes),
                )],
                BlockProvenance::ObservedRead,
            ),
        ],
    );
    landing.kind = Some("Delta Lake table".into());
    if let Some(base) = &i.recipe.base {
        let members = base.members.iter().chain(&base.sidecars);
        landing.blocks.push(properties(
            "Checkpoint base",
            vec![
                key("Checkpoint version", exact_integer(base.version)),
                key(
                    "Checkpoint action records",
                    Value::count(members.clone().map(|m| m.action_count as u64).sum()),
                ),
                key(
                    "Checkpoint members",
                    Value::count((base.members.len() + base.sidecars.len()) as u64),
                ),
                key(
                    "Captured checkpoint bytes",
                    byte_value(members.map(|m| m.bytes.len() as u64).sum()),
                ),
            ],
            BlockProvenance::DecoderNative,
        ));
        landing.actions.push(checkpoint::base_link());
    }
    // What the Open could not settle is the table's, so the Properties Tool
    // states it with the table's other properties (D19).
    landing.blocks.extend(open_caveats(&overview.warnings));
    draw_cards(&mut landing, TARGET);
    landing.breadcrumbs.clear();
    let specifications = [
        ("schema", "Schema", SCHEMA),
        ("history", "History", HISTORY),
        ("files", "Files", DATA_FILE),
        ("metadata", "Metadata", FILE),
    ];
    let mut outline = vec![OutlineNode {
        id: "overview".into(),
        label: "Overview".into(),
        icon: Some(TARGET.into()),
        page_id: Some("overview".into()),
        ..Default::default()
    }];
    let mut pages = vec![landing];
    for (id, title, icon) in specifications {
        outline.push(OutlineNode {
            id: id.into(),
            label: title.into(),
            icon: Some(icon.into()),
            page_id: Some(id.into()),
            count: match id {
                "schema" => Some(i.metadata.schema.nodes.len().saturating_sub(1) as u64),
                "history" => Some(i.history.len() as u64),
                "files" => Some(i.active_files.len() as u64),
                _ => None,
            },
            more: (id == "files" && !i.active_files.is_empty())
                .then(|| operation("files", json!({"outline":true}))),
            ..Default::default()
        });
        pages.push(deferred(descriptor(id, title, icon, id, json!({}))));
    }
    if i.recipe.base.is_some() {
        outline.push(OutlineNode {
            id: "checkpoint".into(),
            label: "Checkpoint base".into(),
            icon: Some(FILE.into()),
            page_id: Some("checkpoint".into()),
            ..Default::default()
        });
        pages.push(deferred(descriptor(
            "checkpoint",
            "Checkpoint base",
            FILE,
            "checkpoint",
            json!({}),
        )));
    }
    for (id, title, icon, count) in [
        ("tombstones", "Tombstones", TOMBSTONE, i.tombstones.len()),
        ("transactions", "Transactions", FILE, i.transactions.len()),
        ("domains", "Domain actions", FILE, i.domains.len()),
    ] {
        outline.push(OutlineNode {
            id: id.into(),
            label: title.into(),
            icon: Some(icon.into()),
            page_id: Some(id.into()),
            count: Some(count as u64),
            ..Default::default()
        });
        pages.push(deferred(descriptor(
            id,
            title,
            icon,
            "state",
            json!({"section":id}),
        )));
    }
    InspectionDocumentV1::new(
        source_title(&overview.source_name, "Delta table"),
        outline,
        pages,
    )
}

/// A node's parent among the declared fields: none for a top-level field,
/// whose parent is the leaf's synthetic root struct (D27).
fn declared_parent(node: &prisena_delta::DeltaSchemaNode) -> Option<usize> {
    node.parent.filter(|parent| *parent != 0)
}

pub(super) fn schema(i: &DeltaInspection, offset: u32) -> Result<Page, AdapterFailure> {
    let nodes = &i.metadata.schema.nodes;
    // The schema starts at its top-level fields: the leaf's synthetic root
    // struct is not the table's, so it is neither listed nor counted (D27).
    let declared = nodes.len().saturating_sub(1);
    let offset = start(offset, declared, "delta-schema")?;
    let end = (offset + WINDOW).min(declared);
    let mut ids = BTreeSet::new();
    for selected in offset + 1..end + 1 {
        let mut current = Some(selected);
        while let Some(id) = current {
            let node = nodes
                .get(id)
                .ok_or_else(|| failure("delta-schema-parent"))?;
            if node.ordinal != id || node.parent.is_none_or(|parent| parent >= id) {
                return Err(failure("delta-schema-parent"));
            }
            ids.insert(id);
            current = declared_parent(node);
        }
    }
    let mut rows = Vec::new();
    for id in ids {
        let node = &nodes[id];
        let mut depth = 1u8;
        let mut parent = declared_parent(node);
        while let Some(id) = parent {
            depth = depth
                .checked_add(1)
                .filter(|d| *d <= 32)
                .ok_or_else(|| failure("delta-schema-depth"))?;
            parent = declared_parent(
                nodes
                    .get(id)
                    .ok_or_else(|| failure("delta-schema-parent"))?,
            );
        }
        rows.push(TreeTableRow {
            id: format!("field-{id}"),
            parent_id: declared_parent(node).map(|id| format!("field-{id}")),
            depth,
            cells: vec![
                cell(&node.name),
                Value::count(node.ordinal as u64),
                type_value(&node.data_type),
                node.nullable
                    .map_or_else(|| Value::absent("not declared"), Value::boolean),
                node.mapping_id
                    .map_or_else(|| Value::absent("not declared"), number_cell),
                node.physical_name
                    .as_deref()
                    .map_or_else(|| Value::absent("not declared"), cell),
            ],
            link: None,
            icon: Some(SCHEMA.into()),
        });
    }
    // Figures, the fields by family, then the nodes (D26, ADR-0177).
    let fields = nodes.iter().filter(|node| node.parent == Some(0)).count();
    let mut blocks = vec![facts(
        "Schema",
        vec![
            key("Top-level fields", Value::count(fields as u64))
                .with_icon(SCHEMA)
                .with_detail("Declared by the schema"),
            key(
                "Nested fields",
                Value::count(nodes.len().saturating_sub(1 + fields) as u64),
            )
            .with_icon(SCHEMA)
            .with_detail("Inside a struct, array or map"),
            key(
                "Partition columns",
                Value::count(i.metadata.partition_columns.len() as u64),
            )
            .with_icon(SCHEMA)
            .with_detail("Declared by the metadata"),
        ],
        true,
        BlockProvenance::SourceArtifact,
    )];
    blocks.extend(field_families(i));
    blocks.push(Block::TreeTable {
        title: Some("Declared schema nodes".into()),
        columns: vec![
            column("name", "Name", ValueKind::Text),
            column("ordinal", "Ordinal", ValueKind::Number),
            column("type", "Type", ValueKind::Type),
            column("nullable", "Nullable", ValueKind::Boolean),
            column("mapping", "Mapping ID", ValueKind::Number),
            column("physical", "Physical name", ValueKind::Text),
        ],
        rows,
        expanded: TreeTableExpansion::All {},
        filterable: true,
        total: Some(declared as u64),
        more: (end < declared).then(|| operation("schema", json!({"offset":end}))),
        tool: None,
        icon: Some(SCHEMA.into()),
        tone: None,
        provenance: Some(BlockProvenance::SourceArtifact),
    });
    let mut p = page("schema", "Schema", SCHEMA, blocks);
    p.actions
        .push(link(raw_descriptor(i, "schema", 0, None, None)));
    checkpoint::source_action(i, &mut p, true);
    Ok(p)
}

pub(super) fn history(i: &DeltaInspection, offset: u32) -> Result<Page, AdapterFailure> {
    let offset = start(offset, i.history.len(), "delta-history")?;
    let rows = i
        .history
        .iter()
        .skip(offset)
        .take(WINDOW)
        .map(|c| {
            vec![
                link(raw_descriptor(i, "log", 0, None, Some(c.version))),
                number_cell(c.version),
                timestamp(c.timestamp),
                c.operation
                    .as_deref()
                    .map_or_else(|| Value::absent("not declared"), cell),
                number_cell(c.counts.add),
                number_cell(c.counts.remove),
                number_cell(c.counts.metadata),
                number_cell(c.counts.protocol),
                number_cell(c.counts.cdc),
            ]
        })
        .collect();
    // Figures, each commit's actions, then the commits (D26, ADR-0177).
    let mut blocks = vec![facts(
        "History",
        vec![
            key("Commits", Value::count(i.history.len() as u64))
                .with_icon(HISTORY)
                .with_detail("Captured JSON commits listed"),
            key("Selected Version", exact_integer(i.version))
                .with_icon(COMMIT)
                .with_detail("The Version this Open reads"),
            key(
                "Checkpoint",
                i.recipe.base.as_ref().map_or_else(
                    || Value::absent("No checkpoint is read"),
                    |base| exact_integer(base.version),
                ),
            )
            .with_icon(COMMIT)
            .with_detail("The Version replay starts from"),
        ],
        true,
        BlockProvenance::DecoderNative,
    )];
    blocks.extend(commit_actions(i));
    blocks.push(table(
        "Captured commit declarations",
        HISTORY,
        vec![
            column("log", "Source JSON", ValueKind::Link),
            column("version", "Version", ValueKind::Number),
            column("timestamp", "commitInfo timestamp", ValueKind::Timestamp),
            column("operation", "Operation", ValueKind::Text),
            column("add", "Add", ValueKind::Number),
            column("remove", "Remove", ValueKind::Number),
            column("metadata", "Metadata", ValueKind::Number),
            column("protocol", "Protocol", ValueKind::Number),
            column("cdc", "CDF actions", ValueKind::Number),
        ],
        rows,
        offset,
        i.history.len(),
        "history",
    ));
    let mut p = page("history", "History", HISTORY, blocks);
    // A checkpoint base leaves the earlier commits out of this listing.
    if let Some(base) = &i.recipe.base {
        p.blocks.push(properties(
            "Coverage",
            vec![key(
                "Listed commits",
                Value::text(format!("After checkpoint Version {}", base.version)),
            )],
            BlockProvenance::DecoderNative,
        ));
    }
    Ok(p)
}

/// A held data file's footer link, by its active ordinal; none for a file
/// this Open does not hold.
pub(super) type Footer<'a> = &'a dyn Fn(usize) -> Option<Value>;
const NOT_HELD: &str = "Not held by this Open";

pub(super) fn files(
    i: &DeltaInspection,
    offset: u32,
    footer: Footer<'_>,
) -> Result<Page, AdapterFailure> {
    let offset = start(offset, i.active_files.len(), "delta-files")?;
    let rows = i
        .active_files
        .iter()
        .enumerate()
        .skip(offset)
        .take(WINDOW)
        .map(|(n, f)| {
            vec![
                link(file_descriptor(i, n as u32)),
                cell(&f.relative_path),
                f.added_version
                    .map_or_else(|| Value::absent("not established"), number_cell),
                byte_cell(f.size),
                f.declared_records
                    .map_or_else(|| Value::absent("not declared"), number_cell),
                Value::boolean(f.deletion_vector.is_some()),
                Value::count(f.partition_values.len() as u64),
                footer(n).unwrap_or_else(|| Value::absent(NOT_HELD)),
            ]
        })
        .collect();
    // Figures, the files' bytes, then the listing (D26, ADR-0177).
    let deletion_vectors = i
        .active_files
        .iter()
        .filter(|f| f.deletion_vector.is_some())
        .count();
    Ok(page(
        "files",
        "Files",
        DATA_FILE,
        vec![
            facts(
                "Data files",
                vec![
                    key("Data files", Value::count(i.active_files.len() as u64))
                        .with_icon(DATA_FILE)
                        .with_detail(format!("Active at Version {}", i.version)),
                    key(
                        "Declared data bytes",
                        declared_bytes(i).map_or_else(
                            || Value::absent("A declared size is past the exact range"),
                            Value::bytes,
                        ),
                    )
                    .with_icon(DATA_FILE)
                    .with_detail("Of the active Adds"),
                    key("Deletion vectors", Value::count(deletion_vectors as u64))
                        .with_icon(DATA_FILE)
                        .with_detail("Files that declare one"),
                ],
                true,
                BlockProvenance::DecoderNative,
            ),
            file_sizes(i),
            table(
                "Active Add references",
                DATA_FILE,
                vec![
                    column("file", "File", ValueKind::Link),
                    column("path", "Decoded relative reference", ValueKind::Text),
                    column("version", "Added version", ValueKind::Number),
                    column("size", "Declared file bytes", ValueKind::Bytes),
                    column("records", "Declared physical records", ValueKind::Number),
                    column("dv", "DV declaration", ValueKind::Boolean),
                    column("partitions", "Partition values", ValueKind::Number),
                    column("footer", "Footer", ValueKind::Link),
                ],
                rows,
                offset,
                i.active_files.len(),
                "files",
            ),
        ],
    ))
}

pub(super) fn file_outline(
    i: &DeltaInspection,
    offset: u32,
) -> Result<(Vec<OutlineNode>, Option<OperationRef>), AdapterFailure> {
    let offset = start(offset, i.active_files.len(), "delta-file-outline")?;
    let end = (offset + WINDOW).min(i.active_files.len());
    let nodes = (offset..end)
        .map(|n| OutlineNode {
            id: format!("file-{n}"),
            label: file_title(i, n as u32),
            icon: Some(DATA_FILE.into()),
            deferred_page: Some(file_descriptor(i, n as u32)),
            ..Default::default()
        })
        .collect();
    Ok((
        nodes,
        (end < i.active_files.len())
            .then(|| operation("files", json!({"outline":true,"offset":end}))),
    ))
}

pub(super) fn file(
    i: &DeltaInspection,
    ordinal: u32,
    footer: Footer<'_>,
) -> Result<Page, AdapterFailure> {
    let f = i
        .active_files
        .get(ordinal as usize)
        .ok_or_else(|| failure("delta-file"))?;
    let mut blocks = vec![
        // The file's figures; its declarations are the Properties Tool's
        // (D26, ADR-0158).
        facts(
            "Data file",
            vec![
                key("Declared file bytes", byte_value(f.size))
                    .with_icon(DATA_FILE)
                    .with_detail("Declared by its Add"),
                key(
                    "Declared physical records",
                    f.declared_records
                        .map_or_else(|| Value::absent("not declared"), exact_integer),
                )
                .with_icon(DATA_FILE)
                .with_detail("Before any deletion vector"),
                key(
                    "Partition values",
                    Value::link(
                        f.partition_values.len().to_string(),
                        LinkTarget::DeferredPage {
                            page: Box::new(state::file_fields_descriptor(i, ordinal)),
                        },
                    ),
                )
                .with_icon(SCHEMA)
                .with_detail("Declared by its Add"),
                key(
                    "Deleted rows",
                    f.deletion_vector.as_ref().map_or_else(
                        || Value::absent("No deletion vector is declared"),
                        |dv| exact_integer(dv.cardinality),
                    ),
                )
                .with_icon(DATA_FILE)
                .with_detail("Its deletion vector's cardinality"),
            ],
            true,
            BlockProvenance::SourceArtifact,
        ),
        properties(
            "Declared Add",
            vec![
                key("Add path", cell(&f.identity.path)),
                key("Decoded local reference", cell(&f.relative_path)),
                key(
                    "Added version",
                    f.added_version
                        .map_or_else(|| Value::absent("not established"), exact_integer),
                ),
                key("Action origin", checkpoint::origin(i, &f.origin)),
                key(
                    "Base row ID",
                    f.base_row_id
                        .map_or_else(|| Value::absent("not declared"), exact_integer),
                ),
                key(
                    "Default row commit version",
                    f.default_row_commit_version
                        .map_or_else(|| Value::absent("not declared"), exact_integer),
                ),
                key(
                    "Clustering provider",
                    f.clustering_provider
                        .as_deref()
                        .map_or_else(|| Value::absent("not declared"), cell),
                ),
                key(
                    "Declared tags",
                    f.tags.as_ref().map_or_else(
                        || Value::absent("not declared or null"),
                        |tags| Value::count(tags.len() as u64),
                    ),
                ),
                key("Declared file bytes", byte_value(f.size)),
                key(
                    "Declared modification timestamp",
                    timestamp(f.modification_time),
                ),
                key("dataChange", Value::boolean(f.data_change)),
            ],
            BlockProvenance::SourceArtifact,
        ),
        facts(
            "Declared statistics",
            vec![
                key(
                    "Stats string bytes",
                    f.stats_raw.as_ref().map_or_else(
                        || Value::absent("not declared"),
                        |s| byte_value(s.len() as u64),
                    ),
                ),
                // The declared statistics as captured, beside their size
                // rather than on the page's bar.
                key(
                    "Stats string",
                    if f.stats_raw.is_some() {
                        link(raw_descriptor(i, "stats", 0, Some(ordinal), None))
                    } else {
                        Value::absent("not declared")
                    },
                ),
            ],
            false,
            BlockProvenance::SourceArtifact,
        ),
    ];
    // Its declared column statistics, as the Add states them; never summed
    // across files (D27, D2). Every partition value and tag is on its
    // declared-values page, which its Partition values figure opens.
    blocks.extend(column_statistics(i, f));
    blocks.push(dv(f));
    let mut p = page(
        format!("file-{ordinal}"),
        file_title(i, ordinal),
        DATA_FILE,
        blocks,
    );
    p.kind = Some("Data file".into());
    p.breadcrumbs = file_trail(i, ordinal);
    // A held file's footer is its first way on, as on the landing page.
    p.actions.extend(footer(ordinal as usize));
    p.actions.push(checkpoint::origin(i, &f.origin));
    p.actions.push(state::file_fields_link(i, ordinal));
    if f.deletion_vector.is_some() {
        p.actions.push(link(value::descriptor(
            i,
            ValueRequest::FileDeletionVector {
                file: ordinal,
                offset: 0,
            },
        )));
    }
    draw_cards(&mut p, DATA_FILE);
    Ok(p)
}
/// A file's declared column statistics: each top-level column's minimum,
/// maximum and null count as its Add's statistics declare them, in schema
/// order, keyed by its physical name under column mapping. None without
/// declared statistics or a column they name.
fn column_statistics(i: &DeltaInspection, f: &DeltaFile) -> Option<Block> {
    let stats = f.stats.as_deref()?;
    let declared = |section: &str, key: &str| stats.get(section).and_then(|values| values.get(key));
    let columns = i
        .metadata
        .schema
        .nodes
        .iter()
        .filter(|node| node.parent == Some(0))
        .filter_map(|node| {
            let key = node.physical_name.as_deref().unwrap_or(&node.name);
            let (minimum, maximum, nulls) = (
                declared("minValues", key),
                declared("maxValues", key),
                declared("nullCount", key),
            );
            (minimum.is_some() || maximum.is_some() || nulls.is_some())
                .then_some((node, minimum, maximum, nulls))
        })
        .collect::<Vec<_>>();
    if columns.is_empty() {
        return None;
    }
    let undeclared = || Value::absent("not declared");
    let rows = columns
        .iter()
        .take(WINDOW)
        .map(|(node, minimum, maximum, nulls)| {
            vec![
                cell(&node.name),
                minimum.map_or_else(undeclared, json_cell),
                maximum.map_or_else(undeclared, json_cell),
                nulls.map_or_else(undeclared, |count| {
                    count
                        .as_u64()
                        .map_or_else(|| json_cell(count), exact_integer)
                }),
            ]
        })
        .collect();
    Some(Block::Table {
        title: Some("Declared column statistics".into()),
        columns: vec![
            column("column", "Column", ValueKind::Text),
            column("minimum", "Declared minimum", ValueKind::Text),
            column("maximum", "Declared maximum", ValueKind::Text),
            column("nulls", "Declared null count", ValueKind::Number),
        ],
        rows,
        offset: None,
        total: Some(columns.len() as u64),
        more: None,
        previous: None,
        tool: None,
        icon: Some(SCHEMA.into()),
        tone: None,
        provenance: Some(BlockProvenance::SourceArtifact),
    })
}
fn dv(f: &DeltaFile) -> Block {
    let rows = match &f.deletion_vector {
        None => vec![key("Descriptor", Value::absent("not declared"))],
        Some(dv) => vec![
            key(
                "Storage",
                Value::text(match dv.identity.storage {
                    prisena_delta::DeltaDvStorage::Inline => "inline",
                    prisena_delta::DeltaDvStorage::UuidRelative => "UUID-relative",
                }),
            ),
            key("Declared identity", cell(&dv.identity.path_or_inline)),
            key(
                "Offset",
                dv.identity
                    .offset
                    .map_or_else(|| Value::absent("not declared"), exact_integer),
            ),
            key("Declared bytes", byte_value(dv.size_in_bytes)),
            key("Declared cardinality", exact_integer(dv.cardinality)),
            key(
                "Maximum row index",
                dv.max_row_index
                    .map_or_else(|| Value::absent("not declared"), exact_integer),
            ),
            key("Payload", Value::absent("not read")),
        ],
    };
    properties(
        "Deletion vector declaration",
        rows,
        BlockProvenance::SourceArtifact,
    )
}

fn json_type(value: &Json) -> &'static str {
    match value {
        Json::Null => "null",
        Json::Bool(_) => "boolean",
        Json::Number(_) => "number",
        Json::String(_) => "string",
        Json::Array(_) => "array",
        Json::Object(_) => "object",
    }
}
fn json_cell(value: &Json) -> Value {
    match value {
        Json::String(s) => cell(s),
        Json::Null => Value::text("null"),
        Json::Bool(v) => Value::text(v.to_string()),
        Json::Number(v) => Value::text(v.to_string()),
        _ => Value::absent("structured value; read the complete retained value"),
    }
}
pub(super) fn metadata(i: &DeltaInspection, offset: u32) -> Result<Page, AdapterFailure> {
    let m = &i.metadata;
    let total = value::metadata_total(i);
    let offset = start(offset, total, "delta-metadata")?;
    let entries = (offset..(offset + WINDOW).min(total))
        .map(|entry| {
            let item =
                value::metadata_entry(i, entry).ok_or_else(|| failure("delta-metadata-entry"))?;
            Ok(vec![
                link(value::descriptor(
                    i,
                    ValueRequest::Metadata {
                        entry: entry as u32,
                        part: value::TextPart::Value,
                        offset: 0,
                    },
                )),
                cell(&item.section),
                cell(&item.name),
                Value::text(item.value.kind()),
                item.value.cell(),
                value::metadata_source(i, item.origin),
            ])
        })
        .collect::<Result<Vec<_>, AdapterFailure>>()?;
    // Figures, then the entries; the table's declarations are the
    // Properties Tool's (D26, ADR-0158).
    let mut p = page(
        "metadata",
        "Metadata",
        FILE,
        vec![
            facts(
                "Metadata",
                vec![
                    key("Metadata entries", Value::count(total as u64))
                        .with_icon(FILE)
                        .with_detail("Decoded from the selected metaData"),
                    key(
                        "Configuration entries",
                        Value::count(m.configuration.len() as u64),
                    )
                    .with_icon(FILE)
                    .with_detail("Declared table properties"),
                    key(
                        "Partition columns",
                        Value::count(m.partition_columns.len() as u64),
                    )
                    .with_icon(SCHEMA)
                    .with_detail("Declared by the metadata"),
                ],
                true,
                BlockProvenance::SourceArtifact,
            ),
            properties(
                "Declared table metadata",
                vec![
                    key("Table ID", cell(&m.id)),
                    key(
                        "Name",
                        m.name
                            .as_deref()
                            .map_or_else(|| Value::absent("not declared"), cell),
                    ),
                    key(
                        "Description",
                        m.description
                            .as_deref()
                            .map_or_else(|| Value::absent("not declared"), cell),
                    ),
                    key("Format provider", cell(&m.format_provider)),
                    key("Created timestamp", timestamp(m.created_time)),
                ],
                BlockProvenance::SourceArtifact,
            ),
            properties(
                "Declared protocol",
                vec![
                    key(
                        "Minimum reader version",
                        Value::count(i.protocol.min_reader_version.into()),
                    ),
                    key(
                        "Minimum writer version",
                        Value::count(i.protocol.min_writer_version.into()),
                    ),
                ],
                BlockProvenance::SourceArtifact,
            ),
            table(
                "Decoded metadata entries",
                FILE,
                vec![
                    column("complete", "Complete retained value", ValueKind::Link),
                    column("section", "Section", ValueKind::Text),
                    column("name", "Name / ordinal", ValueKind::Text),
                    column("type", "Value type", ValueKind::Text),
                    column("value", "Decoded value", ValueKind::Text),
                    column("source", "Source", ValueKind::Link),
                ],
                entries,
                offset,
                total,
                "metadata",
            ),
            properties(
                "Observed log selection",
                vec![
                    key("Selected version", exact_integer(i.version)),
                    key(
                        "Latest observed Version",
                        exact_integer(i.latest_observed_version),
                    ),
                    key(
                        "Requested version",
                        i.requested_version
                            .map_or_else(|| Value::absent("latest selected"), exact_integer),
                    ),
                    key(
                        "Checkpoint filenames observed",
                        Value::count(i.checkpoint_versions.len() as u64),
                    ),
                    key(
                        "_last_checkpoint",
                        if i.last_checkpoint.is_some() {
                            Value::text(
                                "discovery hint; actual captured members supply replay state",
                            )
                        } else {
                            Value::absent("not present")
                        },
                    ),
                ],
                BlockProvenance::ObservedRead,
            ),
        ],
    );
    checkpoint::source_action(i, &mut p, true);
    let protocol = latest_action(i, false);
    if protocol != latest_action(i, true) {
        checkpoint::source_action(i, &mut p, false);
    }
    Ok(p)
}

/// Fixed windows are computed from zero, so arbitrary byte offsets cannot mint pages.
fn json_window(text: &str, offset: u32) -> Result<(usize, usize, Option<usize>), AdapterFailure> {
    let requested = offset as usize;
    let mut start = 0usize;
    let mut previous = None;
    loop {
        let mut end = start.saturating_add(MAX_CODE_BYTES).min(text.len());
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        if start == requested {
            return Ok((start, end, previous));
        }
        if end >= text.len() || end > requested {
            return Err(failure("delta-raw"));
        }
        previous = Some(start);
        start = end;
    }
}

pub(super) fn raw(
    i: &DeltaInspection,
    section: &str,
    offset: u32,
    file: Option<u32>,
    version: Option<u64>,
) -> Result<Page, AdapterFailure> {
    let (text, source) = match (section, file, version) {
        ("schema", None, None) => (i.metadata.schema.raw.as_str(), BytesRequest::Schema {}),
        ("log", None, Some(version)) => (
            std::str::from_utf8(
                &i.captured_logs
                    .iter()
                    .find(|log| log.version == version)
                    .ok_or_else(|| {
                        failure("delta-raw-log").with_static_developer_detail(
                            "This Session has no captured Delta log entry for the requested version",
                        )
                    })?
                    .bytes,
            )
            .map_err(|error| captured_utf8_failure("delta-raw-utf8", error))?,
            BytesRequest::Log {
                version: version.into(),
            },
        ),
        ("stats", Some(file), None) => (
            i.active_files
                .get(file as usize)
                .and_then(|f| f.stats_raw.as_deref())
                .ok_or_else(|| failure("delta-raw-stats"))?,
            BytesRequest::Stats { file },
        ),
        _ => return Err(failure("delta-raw-section")),
    };
    let (start, end, previous) = json_window(text, offset)?;
    let displayable = source_bytes::text_representable(&text[start..end]);
    let representation = if displayable {
        Block::Code {
            title: Some(format!("UTF-8 bytes {start}–{end}")),
            language: "json".into(),
            text: text[start..end].into(),
            tool: None,
            icon: Some(FILE.into()),
            tone: None,
            provenance: Some(if section == "log" {
                BlockProvenance::SourceArtifact
            } else {
                BlockProvenance::DecoderNative
            }),
        }
    } else {
        source_bytes::block(i, &source, "Exact retained UTF-8 bytes")?
    };
    let d = raw_descriptor(i, section, start, file, version);
    let (kind, trail) = (d.kind, d.breadcrumbs);
    let mut p = page(
        d.id,
        d.title,
        FILE,
        vec![
            facts(
                "Retained JSON coordinates",
                vec![
                    key("Total bytes", byte_value(text.len() as u64))
                        .with_detail("Whole retained text"),
                    key("Byte offset", byte_value(start as u64)).with_detail("Window start"),
                    key("Window bytes", byte_value((end - start) as u64))
                        .with_detail("Window length"),
                ],
                true,
                BlockProvenance::DecoderNative,
            ),
            representation,
        ],
    );
    p.kind = kind;
    p.breadcrumbs = trail;
    if !displayable {
        p.blocks.push(warning(
            "The requested text window contains control characters that the Document text surface cannot represent. The Bytes view preserves the whole retained subject without rewriting it. Log bytes are original captured source bytes. Schema and stats bytes are the declared string contents after JSON-string decoding; their offsets are decoded UTF-8 positions, not source-file positions.",
            "Text representation",
        ));
    }
    if end < text.len() {
        p.actions
            .push(link(raw_descriptor(i, section, end, file, version)));
    }
    if let Some(previous) = previous {
        p.actions
            .push(link(raw_descriptor(i, section, previous, file, version)));
    }
    Ok(p)
}

#[cfg(test)]
#[path = "document_tests.rs"]
mod tests;
