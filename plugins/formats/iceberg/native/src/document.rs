//! Retained projections only. Every declaration is source evidence, never a
//! filesystem reference the adapter can follow.
use std::path::Path;

use prisena_format_worker_runtime::AdapterFailure;
use prisena_iceberg::{CurrentSnapshotDeclaration, IcebergInspection};
use prisena_model::document::{
    Block, BlockProvenance, Breadcrumb, DocumentOverviewV1, InspectionDocumentV1, KeyValueRow,
    LinkTarget, MAX_CODE_BYTES, MAX_TEXT_BYTES, OperationRef, OutlineNode, Page, PageDescriptor,
    TableColumn, Value, ValueKind, hex_of,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

const WINDOW: usize = 32;
const RAW_WINDOW: usize = 8192;
const _: () = assert!(2 * RAW_WINDOW <= MAX_CODE_BYTES);

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Section {
    Properties,
    Schemas,
    Snapshots,
    SnapshotLog,
    MetadataLog,
    Refs,
    PartitionSpecs,
    SortOrders,
}
impl Section {
    pub(super) fn function(self) -> &'static str {
        match self {
            Self::Schemas => "schema",
            Self::Snapshots => "snapshots",
            Self::SnapshotLog | Self::MetadataLog => "history",
            _ => "metadata",
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::Properties => "properties",
            Self::Schemas => "schemas",
            Self::Snapshots => "snapshots",
            Self::SnapshotLog => "snapshot-log",
            Self::MetadataLog => "metadata-log",
            Self::Refs => "refs",
            Self::PartitionSpecs => "partition-specs",
            Self::SortOrders => "sort-orders",
        }
    }
    fn title(self) -> &'static str {
        match self {
            Self::Properties => "Properties",
            Self::Schemas => "Declared schemas",
            Self::Snapshots => "Declared snapshots",
            Self::SnapshotLog => "Snapshot log",
            Self::MetadataLog => "Metadata log",
            Self::Refs => "Snapshot references",
            Self::PartitionSpecs => "Partition specifications",
            Self::SortOrders => "Sort orders",
        }
    }
}
fn operation(function: &str, request: Json) -> OperationRef {
    OperationRef::with_request(format!("iceberg.{function}"), request)
}
fn page(id: String, title: String, blocks: Vec<Block>) -> Page {
    Page {
        id,
        title: title.clone(),
        icon: Some("folder".into()),
        kind: Some("Iceberg metadata".into()),
        breadcrumbs: vec![Breadcrumb::with_icon(title, "folder")],
        tags: Vec::new(),
        actions: Vec::new(),
        blocks,
        load: None,
        detail: None,
    }
}
fn descriptor(id: String, title: String, function: &str, request: Json) -> PageDescriptor {
    PageDescriptor {
        id,
        title: title.clone(),
        kind: Some("Iceberg metadata".into()),
        icon: Some("folder".into()),
        breadcrumbs: vec![Breadcrumb::with_icon(title, "folder")],
        load: operation(function, request),
    }
}
fn section_descriptor(section: Section, offset: usize) -> PageDescriptor {
    descriptor(
        section.key().into(),
        section.title().into(),
        section.function(),
        json!({"section":section,"offset":offset}),
    )
}
fn raw_descriptor(offset: usize) -> PageDescriptor {
    descriptor(
        format!("raw-{offset}"),
        format!("Captured JSON · byte {offset}"),
        "raw",
        json!({"offset":offset}),
    )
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
        LinkTarget::DeferredPage { page: Box::new(d) },
        "dataFile",
    )
}
fn facts(title: &str, rows: Vec<KeyValueRow>) -> Block {
    Block::KeyValues {
        title: Some(title.into()),
        rows,
        layout: None,
        tool: None,
        icon: Some("folder".into()),
        tone: None,
        provenance: Some(BlockProvenance::SourceArtifact),
    }
}
fn warning() -> Block {
    Block::Warnings { items: vec![super::WARNING.into(), "Missing declarations remain unknown. Snapshot-log can retain IDs of expired snapshots. All locations, manifest references and metadata-log paths are display evidence only.".into()], scope: Some("Selected JSON metadata".into()), tool: None, icon: None, tone: None, provenance: Some(BlockProvenance::SourceArtifact) }
}
fn cell(value: &str) -> Value {
    if value.len() > MAX_TEXT_BYTES
        || value
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
    {
        Value::absent("complete value retained in captured JSON")
    } else {
        Value::text(value)
    }
}
fn contains_floating_number(value: &Json) -> bool {
    match value {
        Json::Number(number) => number.is_f64(),
        Json::Array(values) => values.iter().any(contains_floating_number),
        Json::Object(values) => values.values().any(contains_floating_number),
        _ => false,
    }
}
fn declaration(value: &Json) -> Value {
    // Unknown nested integers may have overflowed serde_json's exact integer
    // representation. The admitted depth is bounded; this borrowed walk owns
    // no scratch and refuses the whole parsed declaration before serialization.
    if contains_floating_number(value) {
        return Value::absent("exact numeric projection unavailable; read original captured JSON");
    }
    match serde_json::to_string(value) {
        Ok(value) => cell(&value),
        Err(_) => Value::absent("complete declaration retained in captured JSON"),
    }
}
fn declared(i: &IcebergInspection, key: &str) -> Value {
    i.metadata()
        .get(key)
        .map_or_else(|| Value::absent("not declared"), declaration)
}

/// Landing page: 12 fixed facts, at most nine deferred descriptors, two fixed
/// caveats, an overview with bounded paths and Job identity. Each evidence cell
/// is <=4096 bytes. Six is JSON's maximum escaping multiplier; four covers a
/// geometric encode buffer plus its retained model/overview clone. The fixed
/// 64KiB term covers inline Blocks/Pages/refs and fixed literal copies.
pub(super) fn open_working_quote(
    root_bytes: usize,
    member_bytes: usize,
    job_bytes: usize,
) -> Result<u64, AdapterFailure> {
    let text = 12usize
        .checked_mul(MAX_TEXT_BYTES)
        .and_then(|n| n.checked_add(root_bytes.checked_mul(3)?))
        .and_then(|n| n.checked_add(member_bytes))
        .and_then(|n| n.checked_add(job_bytes.checked_mul(3)?))
        .and_then(|n| n.checked_add(8192))
        .and_then(|n| n.checked_mul(6 * 4))
        .and_then(|n| n.checked_add(64 * 1024))
        .ok_or_else(|| AdapterFailure::new("icebergBudgetExceeded", "document-quote"))?;
    Ok(text as u64)
}
pub(super) fn open(
    i: &IcebergInspection,
    overview: &DocumentOverviewV1,
    selected: &Path,
) -> InspectionDocumentV1 {
    let rows = vec![
        KeyValueRow::new("Format version", Value::count(i.format_version() as u64)),
        KeyValueRow::new(
            "Selected metadata member",
            cell(&selected.display().to_string()),
        ),
        KeyValueRow::new(
            "Captured metadata bytes",
            Value::bytes(i.stats().input_bytes as u64),
        ),
        KeyValueRow::new("Declared table UUID", declared(i, "table-uuid")),
        KeyValueRow::new("Declared location", declared(i, "location")),
        KeyValueRow::new(
            "Current schema ID",
            i.current_schema_id().map_or_else(
                || Value::absent("not declared"),
                |id| Value::text(id.to_string()),
            ),
        ),
        KeyValueRow::new(
            "Current snapshot ID",
            match i.current_snapshot_declaration() {
                CurrentSnapshotDeclaration::NotDeclared => {
                    Value::absent("not declared; current table rows are unknown")
                }
                CurrentSnapshotDeclaration::ExplicitNull => {
                    Value::text("Explicitly no current snapshot (null)")
                }
                CurrentSnapshotDeclaration::ExplicitNone => {
                    Value::text("Explicitly no current snapshot (-1)")
                }
                CurrentSnapshotDeclaration::Selected(id) => Value::text(id.to_string()),
            },
        ),
        KeyValueRow::new(
            "Retained snapshot declarations",
            if i.metadata().contains_key("snapshots") {
                Value::count(i.array("snapshots").len() as u64)
            } else {
                Value::absent("snapshots not declared")
            },
        ),
        KeyValueRow::new("Last sequence number", declared(i, "last-sequence-number")),
        KeyValueRow::new("Last update milliseconds", declared(i, "last-updated-ms")),
        KeyValueRow::new("Selected source revision", cell(&overview.source_revision)),
        KeyValueRow::new("Complete captured JSON", link(raw_descriptor(0))),
    ];
    let mut landing = page(
        "overview".into(),
        "Selected Iceberg metadata".into(),
        vec![facts("Declared metadata", rows), warning()],
    );
    // The landing page names the table, so it draws the table's mark; the
    // other pages keep theirs until Iceberg's own page pass.
    landing.icon = Some("icebergTable".into());
    landing.breadcrumbs = vec![Breadcrumb::with_icon(landing.title.clone(), "icebergTable")];
    let mut pages = vec![landing];
    let mut outline = vec![OutlineNode {
        id: "overview".into(),
        label: "Selected metadata".into(),
        page_id: Some("overview".into()),
        ..Default::default()
    }];
    for section in [
        Section::Schemas,
        Section::Snapshots,
        Section::PartitionSpecs,
        Section::SortOrders,
        Section::Refs,
        Section::Properties,
        Section::SnapshotLog,
        Section::MetadataLog,
    ] {
        let descriptor = section_descriptor(section, 0);
        outline.push(OutlineNode {
            id: descriptor.id.clone(),
            label: descriptor.title.clone(),
            page_id: Some(descriptor.id.clone()),
            ..Default::default()
        });
        pages.push(deferred(descriptor));
    }
    let raw = raw_descriptor(0);
    outline.push(OutlineNode {
        id: raw.id.clone(),
        label: "Captured JSON".into(),
        page_id: Some(raw.id.clone()),
        ..Default::default()
    });
    pages.push(deferred(raw));
    InspectionDocumentV1::new("Iceberg metadata", outline, pages)
}
fn column(id: &str, label: &str) -> TableColumn {
    TableColumn {
        id: id.into(),
        label: label.into(),
        kind: ValueKind::Text,
        tone: None,
        level: None,
    }
}
fn declarations(i: &IcebergInspection, section: Section) -> &[Json] {
    match section {
        Section::Schemas => i.schemas(),
        Section::PartitionSpecs if !i.metadata().contains_key("partition-specs") => i
            .metadata()
            .get("partition-spec")
            .map_or(&[], std::slice::from_ref),
        _ => i.array(section.key()),
    }
}
pub(super) fn section(
    i: &IcebergInspection,
    section: Section,
    offset: u32,
) -> Result<Page, AdapterFailure> {
    let declared = match section {
        Section::Schemas => {
            i.metadata().contains_key("schemas") || i.metadata().contains_key("schema")
        }
        Section::PartitionSpecs => {
            i.metadata().contains_key("partition-specs")
                || i.metadata().contains_key("partition-spec")
        }
        _ => i.metadata().contains_key(section.key()),
    };
    if !declared {
        if offset != 0 {
            return Err(AdapterFailure::new("invalidWindow", "iceberg-metadata"));
        }
        return Ok(page(
            section.key().into(),
            section.title().into(),
            vec![facts(
                "Coverage",
                vec![
                    KeyValueRow::new(
                        "Evidence",
                        Value::absent(
                            "not declared in the selected metadata; no zero or complete collection is inferred",
                        ),
                    ),
                    KeyValueRow::new("Captured source", link(raw_descriptor(0))),
                ],
            )],
        ));
    }
    // Two borrowed iterators keep all source strings/Values in the original
    // immutable tree. There is no retained or transient copy of its collection.
    let mut entries: Box<dyn Iterator<Item = (String, &Json)> + '_> = match section {
        Section::Properties | Section::Refs => Box::new(
            i.metadata()
                .get(section.key())
                .and_then(Json::as_object)
                .into_iter()
                .flat_map(|map| map.iter())
                .map(|(key, value)| (key.clone(), value)),
        ),
        _ => Box::new(
            declarations(i, section)
                .iter()
                .enumerate()
                .map(|(n, value)| (format!("Declaration {n}"), value)),
        ),
    };
    let total = match section {
        Section::Properties | Section::Refs => i
            .metadata()
            .get(section.key())
            .and_then(Json::as_object)
            .map_or(0, |m| m.len()),
        _ => declarations(i, section).len(),
    };
    let offset = offset as usize;
    if offset > total || (offset == total && total > 0) {
        return Err(AdapterFailure::new("invalidWindow", "iceberg-metadata"));
    }
    let rows = entries
        .by_ref()
        .skip(offset)
        .take(WINDOW)
        .map(|(key, value)| vec![cell(&key), declaration(value)])
        .collect::<Vec<_>>();
    let next = offset + rows.len();
    let table = Block::Table {
        title: Some(section.title().into()),
        columns: vec![
            column("item", "Declaration"),
            column("value", "Parsed JSON projection"),
        ],
        rows,
        offset: Some(offset as u64),
        total: Some(total as u64),
        more: (next < total)
            .then(|| operation(section.function(), json!({"section":section,"offset":next}))),
        previous: (offset > 0).then(|| {
            operation(
                section.function(),
                json!({"section":section,"offset":offset.saturating_sub(WINDOW)}),
            )
        }),
        tool: None,
        icon: Some("dataFile".into()),
        tone: None,
        provenance: Some(BlockProvenance::SourceArtifact),
    };
    Ok(page(
        section.key().into(),
        section.title().into(),
        vec![
            facts(
                "Coverage",
                vec![
                    KeyValueRow::new(
                        "Evidence",
                        Value::text(
                            "Complete declarations remain in captured JSON; parsed projections omit values beyond exact numeric or renderer bounds",
                        ),
                    ),
                    KeyValueRow::new("Captured source", link(raw_descriptor(0))),
                ],
            ),
            table,
        ],
    ))
}
#[track_caller]
fn invalid_captured_utf8(error: std::str::Utf8Error) -> AdapterFailure {
    let detail = if error.error_len().is_some() {
        "Captured Iceberg metadata contains an invalid UTF-8 sequence"
    } else {
        "Captured Iceberg metadata ends in an incomplete UTF-8 sequence"
    };
    AdapterFailure::new("icebergInvalidMetadata", "captured-utf8")
        .with_static_developer_detail(detail)
}
pub(super) fn raw(bytes: &[u8], offset: u32) -> Result<Page, AdapterFailure> {
    let text = std::str::from_utf8(bytes).map_err(|error| invalid_captured_utf8(error))?;
    let start = offset as usize;
    if start > text.len() || !text.is_char_boundary(start) || (start == text.len() && start != 0) {
        return Err(AdapterFailure::new("invalidWindow", "iceberg-raw")
            .with_static_developer_detail(
                "The Raw offset must select a UTF-8 boundary within the captured Iceberg metadata",
            ));
    }
    let mut end = (start + RAW_WINDOW).min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let mut navigation = vec![
        KeyValueRow::new("Window start byte", Value::count(start as u64)),
        KeyValueRow::new("Window end byte", Value::count(end as u64)),
        KeyValueRow::new("Total captured bytes", Value::bytes(text.len() as u64)),
    ];
    if end < text.len() {
        navigation.push(KeyValueRow::new(
            "Next captured window",
            link(raw_descriptor(end)),
        ));
    }
    if start > 0 {
        let mut previous = start.saturating_sub(RAW_WINDOW);
        while !text.is_char_boundary(previous) {
            previous -= 1;
        }
        navigation.push(KeyValueRow::new(
            "Previous captured window",
            link(raw_descriptor(previous)),
        ));
    }
    let window = &text[start..end];
    let (caption, language, code) = if window
        .chars()
        .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
    {
        ("Captured bytes (hex)", "text", hex_of(window.as_bytes()))
    } else {
        (
            "Original JSON bytes decoded as UTF-8",
            "json",
            window.into(),
        )
    };
    Ok(page(
        format!("raw-{start}"),
        format!("Captured JSON · byte {start}"),
        vec![
            facts("Captured source window", navigation),
            Block::Code {
                title: Some(caption.into()),
                language: language.into(),
                text: code,
                tool: None,
                icon: Some("dataFile".into()),
                tone: None,
                provenance: Some(BlockProvenance::SourceArtifact),
            },
        ],
    ))
}

/// Borrowed dimensions of the existing legacy renderer. In particular skipped
/// map keys are cloned by its iterator and selected declarations serialize in
/// full before cell truncation; both remain explicit prior-payment terms.
pub(crate) struct LegacyDimensions {
    pub(crate) rows: usize,
    pub(crate) rendered_text: usize,
    pub(crate) temporary_requests: usize,
    pub(crate) iterator_bytes: usize,
}
struct CountJson(usize);
impl std::io::Write for CountJson {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self
            .0
            .checked_add(bytes.len())
            .ok_or(std::io::ErrorKind::OutOfMemory)?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn dimension_add(a: usize, b: usize) -> Result<usize, AdapterFailure> {
    a.checked_add(b)
        .ok_or_else(|| AdapterFailure::new("icebergBudgetExceeded", "legacy-quote"))
}
fn rendered_bytes(bytes: usize) -> usize {
    // Truncated/control cells are absent values with fixed evidence text. A
    // short JSON serialization can still contain DEL/C1, so include that text.
    if bytes > MAX_TEXT_BYTES {
        128
    } else {
        bytes.max(128)
    }
}
pub(crate) fn legacy_dimensions(
    inspection: &IcebergInspection,
    section: Section,
    offset: u32,
) -> Result<LegacyDimensions, AdapterFailure> {
    let declared = match section {
        Section::Schemas => {
            inspection.metadata().contains_key("schemas")
                || inspection.metadata().contains_key("schema")
        }
        Section::PartitionSpecs => {
            inspection.metadata().contains_key("partition-specs")
                || inspection.metadata().contains_key("partition-spec")
        }
        _ => inspection.metadata().contains_key(section.key()),
    };
    if !declared {
        if offset != 0 {
            return Err(AdapterFailure::new("invalidWindow", "iceberg-metadata"));
        }
        return Ok(LegacyDimensions {
            rows: 0,
            rendered_text: 0,
            temporary_requests: 0,
            iterator_bytes: 0,
        });
    }
    let offset = offset as usize;
    let mut out = LegacyDimensions {
        rows: 0,
        rendered_text: 0,
        temporary_requests: 0,
        iterator_bytes: 0,
    };
    let mut value = |key_bytes: usize, value: &Json| -> Result<(), AdapterFailure> {
        out.rows += 1;
        out.rendered_text = dimension_add(out.rendered_text, rendered_bytes(key_bytes))?;
        if contains_floating_number(value) {
            out.rendered_text = dimension_add(out.rendered_text, 128)?;
        } else {
            let mut count = CountJson(0);
            // Serializer writes to this stack-only counter, not a String/Vec.
            serde_json::to_writer(&mut count, value)
                .map_err(|_| AdapterFailure::new("icebergInvalidMetadata", "legacy-quote"))?;
            out.temporary_requests =
                dimension_add(
                    out.temporary_requests,
                    count.0.max(128).checked_mul(4).ok_or_else(|| {
                        AdapterFailure::new("icebergBudgetExceeded", "legacy-quote")
                    })?,
                )?;
            out.rendered_text = dimension_add(out.rendered_text, rendered_bytes(count.0))?;
        }
        Ok(())
    };
    match section {
        Section::Properties | Section::Refs => {
            let map = inspection
                .metadata()
                .get(section.key())
                .and_then(Json::as_object);
            let total = map.map_or(0, |map| map.len());
            if offset > total || (offset == total && total > 0) {
                return Err(AdapterFailure::new("invalidWindow", "iceberg-metadata"));
            }
            let iterator = map
                .into_iter()
                .flat_map(|map| map.iter())
                .map(|(key, value)| (key.clone(), value));
            let iterator_bytes = std::mem::size_of_val(&iterator);
            let mut keys = 0usize;
            for (index, (key, entry)) in map
                .into_iter()
                .flat_map(|map| map.iter())
                .take(offset + WINDOW)
                .enumerate()
            {
                keys = dimension_add(keys, key.len())?;
                if index >= offset {
                    value(key.len(), entry)?;
                }
            }
            // String::clone requests exact key len even for skipped entries.
            out.temporary_requests = dimension_add(out.temporary_requests, keys)?;
            out.iterator_bytes = iterator_bytes;
        }
        _ => {
            let entries = declarations(inspection, section);
            let total = entries.len();
            if offset > total || (offset == total && total > 0) {
                return Err(AdapterFailure::new("invalidWindow", "iceberg-metadata"));
            }
            let iterator = entries
                .iter()
                .enumerate()
                .map(|(n, value)| (format!("Declaration {n}"), value));
            let iterator_bytes = std::mem::size_of_val(&iterator);
            for entry in entries.iter().skip(offset).take(WINDOW) {
                value(32, entry)?;
            }
            // Existing map precedes skip; format each traversed index too.
            out.temporary_requests = dimension_add(
                out.temporary_requests,
                (offset + out.rows)
                    .checked_mul(4 * 32)
                    .ok_or_else(|| AdapterFailure::new("icebergBudgetExceeded", "legacy-quote"))?,
            )?;
            out.iterator_bytes = iterator_bytes;
        }
    }
    Ok(out)
}
pub(crate) fn legacy_raw_code_bytes(bytes: &[u8], offset: u32) -> Result<usize, AdapterFailure> {
    let text = std::str::from_utf8(bytes).map_err(|error| invalid_captured_utf8(error))?;
    let start = offset as usize;
    if start > text.len() || !text.is_char_boundary(start) || (start == text.len() && start != 0) {
        return Err(AdapterFailure::new("invalidWindow", "iceberg-raw"));
    }
    let mut end = (start + RAW_WINDOW).min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let window = &text[start..end];
    Ok(window.len()
        * if window
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        {
            2
        } else {
            1
        })
}
