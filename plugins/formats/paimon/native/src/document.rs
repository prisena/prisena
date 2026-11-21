//! Pure bounded projections of retained Paimon metadata. No filesystem access.

use super::append_preview::Withheld;
use super::input::{Inspection, ListRole, MemberKind};
use prisena_format_worker_runtime::AdapterFailure;
use prisena_model::DataTypeFamily;
use prisena_model::document::{
    Block, BlockProvenance, BlockTool, Breadcrumb, DetailPart, DocumentOverviewV1,
    InspectionDocumentV1, KeyValueRow, KeyValuesLayout, LinkTarget, MAX_CODE_BYTES,
    MAX_EXACT_INTEGER, MAX_KEY_VALUE_ROWS, MAX_LABEL_BYTES, OperationRef, OutlineNode, Page,
    PageDescriptor, TableColumn, TypeLayer, Value, ValueKind, hex_of,
};
use prisena_paimon::json::{LogicalType, Schema};
use prisena_paimon::manifest::{BinaryTableStats, FileKind, ManifestEntry};
use prisena_paimon::normalize::IndexManifestEntry;
use prisena_plugin_paimon_wire::{PageRequest, Section};
use prisena_plugin_sdk::document_support::{open_caveats, source_title};
use serde::ser::{Serialize, SerializeSeq, Serializer};
use serde_json::json;
use std::{borrow::Cow, io::Write};

pub(super) const WINDOW: usize = 100;
/// The columns Preview reads, as the landing page's Rows block names them
/// (D23); why it is withheld when it is.
pub(super) type Preview<'a> = Result<&'a [TableColumn], Withheld>;
const CELL_BYTES: usize = 256;
const RAW_BYTES: usize = 8 * 1024;
const _: () = assert!(RAW_BYTES * 2 <= MAX_CODE_BYTES);
const PREVIEW: &str = "preview";
const TARGET: &str = "paimonTable";
/// A card's mark until its page names the concept it is about.
const CARD: &str = "folder";
const COMMIT: &str = "tableCommit";
const MANIFEST: &str = "manifest";
const DATA_FILE: &str = "tableDataFile";
const SCHEMA: &str = "schema";
const BYTES: &str = "bytes";

#[track_caller]
fn failure(subject: &'static str) -> AdapterFailure {
    AdapterFailure::new("invalidWindow", subject)
}
fn key(label: &str, value: Value) -> KeyValueRow {
    KeyValueRow::new(label, value)
}
fn representable(text: &str) -> bool {
    text.chars()
        .all(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
}
fn cell(text: &str) -> Value {
    if text.len() <= CELL_BYTES && representable(text) {
        Value::text(text)
    } else {
        Value::absent(
            "Complete original value is available in its field or captured metadata window",
        )
    }
}
/// A declared integer as a number; past the exact range its digits stay in
/// the reason, never a rounded reading.
fn exact(value: i64) -> Value {
    if value.unsigned_abs() <= MAX_EXACT_INTEGER {
        Value::number(value as f64)
    } else {
        Value::absent(format!("{value} is outside the exact numeric range"))
    }
}
fn optional(value: Option<i64>) -> Value {
    value.map_or_else(|| Value::absent("not declared"), exact)
}
/// Declared Unix milliseconds as a UTC timestamp, as Delta states its own.
fn timestamp(millis: i64) -> Value {
    chrono::DateTime::<chrono::Utc>::from_timestamp_millis(millis).map_or_else(
        || Value::absent(format!("{millis} ms is outside the timestamp range")),
        |time| Value::timestamp(time.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
    )
}
fn bytes(value: u64) -> Value {
    if value <= MAX_EXACT_INTEGER {
        Value::bytes(value)
    } else {
        Value::absent(format!("{value} bytes is outside the exact numeric range"))
    }
}
/// A declared byte count; a negative declaration is stated, not drawn as bytes.
fn declared_bytes(value: i64) -> Value {
    u64::try_from(value).map_or_else(|_| Value::absent(format!("declared {value}")), bytes)
}
fn optional_bytes(value: Option<i64>) -> Value {
    value.map_or_else(|| Value::absent("not declared"), declared_bytes)
}
/// The Data Type family of a declared logical type, by its type root.
fn family(logical: &LogicalType, label: &str) -> DataTypeFamily {
    if matches!(logical, LogicalType::Constructed(_)) {
        return DataTypeFamily::Nested;
    }
    let root = label
        .trim_start()
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    match root.as_str() {
        "TINYINT" | "SMALLINT" | "INT" | "INTEGER" | "BIGINT" | "FLOAT" | "DOUBLE" | "DECIMAL"
        | "NUMERIC" | "DEC" => DataTypeFamily::Number,
        "CHAR" | "VARCHAR" | "STRING" => DataTypeFamily::Text,
        "BOOLEAN" => DataTypeFamily::Boolean,
        "DATE" | "TIME" | "TIMESTAMP" | "TIMESTAMP_LTZ" => DataTypeFamily::Temporal,
        "BINARY" | "VARBINARY" | "BYTES" => DataTypeFamily::Binary,
        "ARRAY" | "MAP" | "MULTISET" | "ROW" => DataTypeFamily::Nested,
        _ => DataTypeFamily::Other,
    }
}
/// A declared logical type beside its Data Type family mark: a scalar as
/// declared, a constructed type by its root (`ARRAY`, `MAP`, `ROW`).
fn type_value(logical: &LogicalType) -> Value {
    let label = match logical {
        LogicalType::Scalar(text) => text.as_str(),
        LogicalType::Constructed(value) => value
            .get("type")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("CONSTRUCTED"),
    };
    if label.len() > CELL_BYTES || !representable(label) {
        return Value::absent("Complete declaration is in its field window");
    }
    Value::data_type(label, family(logical, label), TypeLayer::Logical)
}
fn role(role: ListRole) -> &'static str {
    match role {
        ListRole::Base => "Base",
        ListRole::Delta => "Delta",
        ListRole::Changelog => "Changelog",
    }
}
fn kind(kind: FileKind) -> &'static str {
    match kind {
        FileKind::Add => "ADD",
        FileKind::Delete => "DELETE",
    }
}
fn section(section: Section) -> (&'static str, &'static str, &'static str) {
    match section {
        Section::Overview => ("overview", "Overview", TARGET),
        Section::Schema => ("schema", "Schemas", SCHEMA),
        Section::Snapshot => ("snapshot", "Snapshot", COMMIT),
        Section::Manifests => ("manifests", "Manifests", MANIFEST),
        Section::Files => ("files", "Data files", DATA_FILE),
        Section::Index => ("index", "Index manifests", MANIFEST),
        Section::Raw => ("raw", "Captured metadata", BYTES),
    }
}
/// The mark of the level a request reaches: a manifest's record names a
/// data file and a manifest list's record a manifest; every other level
/// draws its section's mark.
fn level_icon(i: &Inspection, request: &PageRequest) -> &'static str {
    match (
        request.section,
        request.member,
        request.item,
        &request.field,
    ) {
        (Section::Manifests, Some(member), Some(_), None) if is_list(i, member) => MANIFEST,
        (Section::Manifests, _, Some(_), None) => DATA_FILE,
        _ => section(request.section).2,
    }
}
/// Whether a Manifests member is a manifest list, whose records reference
/// manifests rather than data files.
fn is_list(i: &Inspection, member: u32) -> bool {
    i.lists.iter().any(|list| list.member == member as usize)
}
fn request(section: Section) -> PageRequest {
    PageRequest {
        section,
        ..Default::default()
    }
}
fn operation(request: &PageRequest) -> OperationRef {
    OperationRef::with_request("paimon.page", json!(request))
}
fn identity(request: &PageRequest) -> String {
    let (key, _, _) = section(request.section);
    let mut id = if request.section == Section::Overview {
        "overview".into()
    } else {
        format!("paimon-{key}")
    };
    if let Some(member) = request.member {
        id.push_str(&format!("-member-{member}"));
    }
    if let Some(item) = request.item {
        id.push_str(&format!("-item-{item}"));
    }
    if let Some(field) = &request.field {
        id.push_str(&format!("-field-{field}"));
    }
    if request.field.is_some() || (request.section == Section::Raw && request.member.is_some()) {
        id.push_str(&format!("-byte-{}", request.raw_offset));
    }
    id
}
/// A page's title names its subject (D22): a data file, manifest, list or
/// captured member by its file name, a schema by its id and a field by its
/// name. A subject with no name a label holds takes its ordinal, and a
/// declared value's page adds its field.
fn title(i: &Inspection, request: &PageRequest) -> String {
    let subject = subject(i, request)
        .as_deref()
        .and_then(named)
        .map_or_else(|| ordinal(i, request), str::to_owned);
    match &request.field {
        // A long name leaves the field no room in a label: the ordinal then.
        Some(field) => {
            let titled = format!("{subject} · {field}");
            if titled.len() <= MAX_LABEL_BYTES {
                titled
            } else {
                format!("{} · {field}", ordinal(i, request))
            }
        }
        None => subject,
    }
}
/// A name as a title, if a label holds it: nonempty, within the label
/// bound and free of control characters.
pub(super) fn named(name: &str) -> Option<&str> {
    (!name.is_empty() && name.len() <= MAX_LABEL_BYTES && !name.chars().any(char::is_control))
        .then_some(name)
}
/// A path's file name: its last component.
pub(super) fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
/// The subject a request reaches, by its name; none for a section's own
/// page or a member the inspection does not hold.
fn subject<'i>(i: &'i Inspection, request: &PageRequest) -> Option<Cow<'i, str>> {
    match (request.section, request.member, request.item) {
        (Section::Schema, Some(member), None) => Some(Cow::Owned(format!(
            "Schema {}",
            schema_capture(i, member).ok()?.schema.id
        ))),
        (Section::Schema, Some(member), Some(item)) => Some(Cow::Borrowed(
            &schema_capture(i, member)
                .ok()?
                .schema
                .fields
                .get(item as usize)?
                .name,
        )),
        (Section::Files, None, Some(item)) => Some(Cow::Borrowed(file_name(
            &i.entries.get(item as usize)?.file.file_name,
        ))),
        (Section::Manifests | Section::Index | Section::Raw, Some(member), None) => Some(
            Cow::Borrowed(file_name(&i.members.get(member as usize)?.relative)),
        ),
        (Section::Manifests, Some(member), Some(item)) => {
            let name = match i.lists.iter().find(|list| list.member == member as usize) {
                Some(list) => &list.entries.get(item as usize)?.file_name,
                None => {
                    let capture = manifest_capture(i, member).ok()?;
                    &manifest_records(i, capture)
                        .ok()?
                        .get(item as usize)?
                        .file
                        .file_name
                }
            };
            Some(Cow::Borrowed(file_name(name)))
        }
        (Section::Index, Some(member), Some(item)) => Some(Cow::Borrowed(file_name(
            &index_capture(i, member)
                .ok()?
                .entries
                .get(item as usize)?
                .file_name,
        ))),
        _ => None,
    }
}
/// A subject's ordinal title, when it has no name a label holds; a
/// section's own page keeps its section title.
fn ordinal(i: &Inspection, request: &PageRequest) -> String {
    let list = request.member.is_some_and(|member| is_list(i, member));
    match (request.section, request.member, request.item) {
        (Section::Schema, Some(member), None) => format!("Schema #{member}"),
        (Section::Schema, _, Some(item)) => format!("Field #{item}"),
        (Section::Files, _, Some(item)) => format!("Data file #{item}"),
        (Section::Manifests, Some(member), None) if list => format!("Manifest list #{member}"),
        (Section::Manifests, Some(member), None) => format!("Manifest #{member}"),
        (Section::Manifests, _, Some(item)) if list => format!("List record #{item}"),
        (Section::Manifests, _, Some(item)) => format!("Record #{item}"),
        (Section::Index, Some(member), None) => format!("Index manifest #{member}"),
        (Section::Index, _, Some(item)) => format!("Index record #{item}"),
        (Section::Raw, Some(member), _) => format!("Member #{member}"),
        (section, ..) => self::section(section).1.to_owned(),
    }
}
/// A data file's page title: its name, or its ordinal when the name is no
/// label. The Data files page, a row annotation and a footer's way back all
/// title the page so.
pub(super) fn file_title(path: &str, entry: usize) -> String {
    named(file_name(path)).map_or_else(|| format!("Data file #{entry}"), str::to_owned)
}
/// What a page is about, its subject bar's eyebrow, by section and depth.
fn page_kind(i: &Inspection, request: &PageRequest) -> &'static str {
    if request.field.is_some() {
        return "Declared value";
    }
    let list = request.member.is_some_and(|member| is_list(i, member));
    match (
        request.section,
        request.member.is_some(),
        request.item.is_some(),
    ) {
        (Section::Overview, ..) => "Paimon table",
        (Section::Schema, false, _) => "Schemas",
        (Section::Schema, true, false) => "Schema",
        (Section::Schema, true, true) => "Schema field",
        (Section::Snapshot, ..) => "Snapshot",
        (Section::Manifests, false, false) => "Manifests",
        (Section::Manifests, true, false) if list => "Manifest list",
        (Section::Manifests, true, false) => "Manifest",
        (Section::Manifests, _, true) if list => "Manifest list record",
        (Section::Manifests, _, true) => "Manifest record",
        (Section::Files, _, false) => "Data files",
        (Section::Files, _, true) => "Data file",
        (Section::Index, false, _) => "Index manifests",
        (Section::Index, true, false) => "Index manifest",
        (Section::Index, true, true) => "Index record",
        (Section::Raw, false, _) => "Captured metadata",
        (Section::Raw, true, _) => "Captured member",
    }
}
/// The page's trail, outermost first: its section, then each level the
/// request descends through, ending with its own crumb.
fn trail(i: &Inspection, request: &PageRequest) -> Vec<Breadcrumb> {
    let (_, parent, icon) = section(request.section);
    let mut crumbs = vec![Breadcrumb::with_icon(parent, icon)];
    let mut level = self::request(request.section);
    if request.member.is_some() {
        level.member = request.member;
        crumbs.push(Breadcrumb::with_icon(title(i, &level), icon));
    }
    if request.item.is_some() {
        level.item = request.item;
        crumbs.push(Breadcrumb::with_icon(
            title(i, &level),
            level_icon(i, &level),
        ));
    }
    if request.field.is_some() {
        crumbs.push(Breadcrumb::with_icon(title(i, request), icon));
    }
    crumbs
}
/// The Data files page's request for one held file's manifest entry.
pub(super) fn file_request(entry: u32) -> PageRequest {
    PageRequest {
        section: Section::Files,
        item: Some(entry),
        ..Default::default()
    }
}
pub(super) fn descriptor(i: &Inspection, request: &PageRequest) -> PageDescriptor {
    let icon = level_icon(i, request);
    PageDescriptor {
        id: identity(request),
        title: title(i, request),
        icon: Some(icon.into()),
        kind: Some(page_kind(i, request).into()),
        breadcrumbs: trail(i, request),
        load: operation(request),
    }
}
fn page(i: &Inspection, request: &PageRequest, blocks: Vec<Block>) -> Page {
    let descriptor = descriptor(i, request);
    Page {
        id: descriptor.id,
        title: descriptor.title,
        icon: descriptor.icon,
        kind: descriptor.kind,
        breadcrumbs: descriptor.breadcrumbs,
        tags: vec![],
        actions: vec![],
        blocks,
        load: None,
        detail: None,
    }
}
/// A data file's own page, as the Data files page links it by its manifest
/// entry ordinal and a row annotation names it: the same descriptor as
/// [`descriptor`] makes from the inspection, given the file's path.
pub(super) fn file_page(path: &str, entry: usize) -> PageDescriptor {
    let request = PageRequest {
        section: Section::Files,
        item: u32::try_from(entry).ok(),
        ..Default::default()
    };
    let title = file_title(path, entry);
    PageDescriptor {
        id: identity(&request),
        breadcrumbs: vec![
            Breadcrumb::with_icon(section(Section::Files).1, DATA_FILE),
            Breadcrumb::with_icon(title.clone(), DATA_FILE),
        ],
        title,
        icon: Some(DATA_FILE.into()),
        kind: Some("Data file".into()),
        load: operation(&request),
    }
}
/// The requests one [`file_page`] makes: its id and title, kind and icon, a
/// trail of two crumbs and a request map of five keys. A test measures the
/// largest entry's within it.
pub(super) const FILE_PAGE_BYTES: usize = 4096;
/// An append data file's own rows (S6e), read into the Preview Tool.
fn file_rows(entry: u32) -> OperationRef {
    OperationRef::with_request("paimon.preview", json!({ "entry": entry }))
}
fn link(i: &Inspection, request: &PageRequest, label: impl Into<String>) -> Value {
    let icon = level_icon(i, request);
    Value::icon_link(
        label,
        LinkTarget::DeferredPage {
            page: Box::new(descriptor(i, request)),
        },
        icon,
    )
}
fn deferred(i: &Inspection, request: &PageRequest) -> Page {
    let descriptor = descriptor(i, request);
    Page {
        id: descriptor.id,
        title: descriptor.title,
        icon: descriptor.icon,
        kind: descriptor.kind,
        breadcrumbs: descriptor.breadcrumbs,
        tags: vec![],
        actions: vec![],
        blocks: vec![],
        load: Some(descriptor.load),
        detail: None,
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
fn properties(title: &str, rows: Vec<KeyValueRow>) -> Block {
    let mut block = facts(title, rows, false, BlockProvenance::DecoderNative);
    if let Block::KeyValues {
        tool, provenance, ..
    } = &mut block
    {
        *tool = Some(BlockTool::Properties);
        *provenance = Some(BlockProvenance::ObservedRead);
    }
    block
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
fn start(offset: u32, total: usize) -> Result<usize, AdapterFailure> {
    let offset = offset as usize;
    if offset > total || (offset == total && total != 0) {
        Err(failure("paimon-window"))
    } else {
        Ok(offset)
    }
}
fn table(
    i: &Inspection,
    title: &str,
    columns: Vec<TableColumn>,
    rows: Vec<Vec<Value>>,
    total: usize,
    request: &PageRequest,
) -> Block {
    let offset = request.offset as usize;
    let next = offset + rows.len();
    let mut previous = request.clone();
    previous.offset = offset.saturating_sub(WINDOW) as u32;
    let mut more = request.clone();
    more.offset = next as u32;
    Block::Table {
        title: Some(title.into()),
        columns,
        rows,
        offset: Some(offset as u64),
        total: Some(total as u64),
        more: (next < total).then(|| operation(&more)),
        previous: (offset > 0).then(|| operation(&previous)),
        tool: None,
        icon: Some(level_icon(i, request).into()),
        tone: None,
        provenance: Some(BlockProvenance::DecoderNative),
    }
}
fn field_request(request: &PageRequest, field: &str) -> PageRequest {
    let mut result = request.clone();
    result.field = Some(field.into());
    result.offset = 0;
    result.raw_offset = 0;
    result.outline = false;
    result
}
fn raw_request(member: usize) -> PageRequest {
    PageRequest {
        section: Section::Raw,
        member: Some(member as u32),
        ..Default::default()
    }
}
const MAX_DECODED_PROJECTION_BYTES: usize = 256 * 1024;
struct BoundedWriter(Vec<u8>);
impl Write for BoundedWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self
            .0
            .len()
            .checked_add(bytes.len())
            .is_none_or(|length| length > MAX_DECODED_PROJECTION_BYTES)
        {
            return Err(std::io::ErrorKind::FileTooLarge.into());
        }
        self.0
            .try_reserve_exact(bytes.len())
            .map_err(|_| std::io::ErrorKind::OutOfMemory)?;
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn json_bytes(value: &impl serde::Serialize) -> Result<Vec<u8>, AdapterFailure> {
    let mut writer = BoundedWriter(Vec::new());
    serde_json::to_writer(&mut writer, value).map_err(|error| {
        let detail = match error.io_error_kind() {
            Some(std::io::ErrorKind::FileTooLarge) => {
                "The decoded Paimon field exceeds the projection byte limit"
            }
            Some(std::io::ErrorKind::OutOfMemory) => {
                "Could not allocate the admitted Paimon field projection buffer"
            }
            _ => "Could not serialize the decoded Paimon field as JSON",
        };
        AdapterFailure::new(
            "fieldProjectionTooLarge",
            "paimon-use-captured-original-metadata",
        )
        .with_static_developer_detail(detail)
    })?;
    Ok(writer.0)
}

/// One source/decoded field window. Original bytes are never rewritten as JSON.
fn code_window(
    i: &Inspection,
    request: &PageRequest,
    original: &[u8],
    label: &str,
    provenance: BlockProvenance,
) -> Result<Page, AdapterFailure> {
    let offset = request.raw_offset as usize;
    if offset > original.len() || (offset == original.len() && offset != 0) {
        return Err(failure("paimon-raw-window"));
    }
    let utf8 = std::str::from_utf8(original)
        .ok()
        .filter(|text| representable(text));
    let mut end = offset.saturating_add(RAW_BYTES).min(original.len());
    if let Some(text) = utf8 {
        if !text.is_char_boundary(offset) {
            return Err(failure("paimon-utf8-window"));
        }
        while !text.is_char_boundary(end) {
            end -= 1;
        }
    }
    let selected = original
        .get(offset..end)
        .ok_or_else(|| failure("paimon-raw-window"))?;
    let (language, text, representation) = match utf8 {
        Some(_) => (
            if matches!(
                original.iter().find(|byte| !byte.is_ascii_whitespace()),
                Some(b'{' | b'[')
            ) {
                "json"
            } else {
                "text"
            },
            std::str::from_utf8(selected)
                .map_err(|_| failure("paimon-utf8-window"))?
                .to_owned(),
            if provenance == BlockProvenance::SourceArtifact {
                "Captured original source UTF-8 bytes"
            } else {
                "Decoded field UTF-8 bytes or encoded decoded declaration"
            },
        ),
        None => (
            "text",
            hex_of(selected),
            if provenance == BlockProvenance::SourceArtifact {
                "Continuous hexadecimal of captured source bytes"
            } else {
                "Continuous hexadecimal of decoded field bytes"
            },
        ),
    };
    let mut blocks = vec![
        facts(
            "Window",
            vec![
                key("Byte offset", Value::count(offset as u64)).with_detail("Window start"),
                key("Returned bytes", bytes(selected.len() as u64)).with_detail("Window length"),
                key("Complete value bytes", bytes(original.len() as u64))
                    .with_detail("Whole value"),
                key("Representation", Value::text(representation))
                    .with_detail("As this window draws it"),
            ],
            true,
            BlockProvenance::DecoderNative,
        ),
        Block::Code {
            title: Some(label.into()),
            language: language.into(),
            text,
            tool: None,
            icon: Some(BYTES.into()),
            tone: None,
            provenance: Some(provenance),
        },
    ];
    let mut navigation = Vec::new();
    if offset > 0 {
        let mut previous = request.clone();
        let mut previous_offset = offset.saturating_sub(RAW_BYTES);
        if let Some(text) = utf8 {
            while !text.is_char_boundary(previous_offset) {
                previous_offset -= 1;
            }
        }
        previous.raw_offset = previous_offset as u32;
        navigation.push(key(
            "Previous window",
            link(i, &previous, format!("Byte {previous_offset}")),
        ));
    }
    if end < original.len() {
        let mut more = request.clone();
        more.raw_offset = end as u32;
        navigation.push(key("Next window", link(i, &more, format!("Byte {end}"))));
    }
    if !navigation.is_empty() {
        blocks.push(facts(
            "Complete value windows",
            navigation,
            false,
            BlockProvenance::DecoderNative,
        ));
    }
    Ok(page(i, request, blocks))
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
/// else consecutive runs of parts, each bar the run's mean, so a long list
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
/// A count as a bar: an exact non-negative count, or why it is not one.
fn bar_count(count: Option<u64>) -> Value {
    count
        .filter(|count| *count <= MAX_EXACT_INTEGER)
        .map_or_else(
            || Value::absent("The declared counts are not one exact count"),
            Value::count,
        )
}
/// The Data files listing's picture: each active file's declared bytes, in
/// the listing's order, each opening its page; a long listing's runs.
fn file_sizes(i: &Inspection) -> Block {
    const TITLE: &str = "Declared bytes per data file";
    let files = i
        .files
        .active_indices
        .iter()
        .filter_map(|&ordinal| Some((ordinal, i.entries.get(ordinal)?)))
        .collect::<Vec<_>>();
    if files.is_empty() {
        return facts(
            TITLE,
            vec![key(
                "Data files",
                Value::absent("The Snapshot has no active data files"),
            )],
            false,
            BlockProvenance::DecoderNative,
        );
    }
    let layout = if files.len() <= 16 {
        KeyValuesLayout::Bars
    } else {
        KeyValuesLayout::Series
    };
    let declared = |entry: &ManifestEntry| u64::try_from(entry.file.file_size).unwrap_or(0);
    let rows = bars(
        &files,
        |n, (ordinal, entry)| {
            let mut detail = request(Section::Files);
            detail.item = Some(*ordinal as u32);
            KeyValueRow::new(format!("File #{n}"), declared_bytes(entry.file.file_size))
                .with_icon(DATA_FILE)
                .with_link(LinkTarget::deferred(descriptor(i, &detail)))
        },
        |(_, entry)| declared(entry),
        |first, last, mean| {
            KeyValueRow::new(format!("Files #{first}–#{last}"), bytes(mean))
                .with_icon(DATA_FILE)
                .with_detail_parts(mean_of(last - first + 1, "files"))
        },
    );
    picture(TITLE, DATA_FILE, layout, rows)
}
/// The landing page's picture: the active data files at each LSM level, each
/// captioned with the bytes they declare and opening the data files.
fn level_files(i: &Inspection) -> Block {
    const TITLE: &str = "Data files per LSM level";
    let mut levels = std::collections::BTreeMap::<i32, (u64, Option<u64>)>::new();
    for entry in i
        .files
        .active_indices
        .iter()
        .filter_map(|&index| i.entries.get(index))
    {
        let (count, declared) = levels.entry(entry.file.level).or_insert((0, Some(0)));
        *count += 1;
        *declared =
            declared.and_then(|sum| sum.checked_add(u64::try_from(entry.file.file_size).ok()?));
    }
    if levels.is_empty() {
        return facts(
            TITLE,
            vec![key(
                "Data files",
                Value::absent("The snapshot has no active data files"),
            )],
            false,
            BlockProvenance::DecoderNative,
        );
    }
    let levels = levels.into_iter().collect::<Vec<_>>();
    let files = descriptor(i, &request(Section::Files));
    let rows = bars(
        &levels,
        |_, (level, (count, declared))| {
            let row = KeyValueRow::new(format!("Level {level}"), Value::count(*count))
                .with_icon(DATA_FILE)
                .with_link(LinkTarget::deferred(files.clone()));
            match declared.filter(|bytes| *bytes <= MAX_EXACT_INTEGER) {
                Some(bytes) => row.with_detail_parts(vec![
                    DetailPart::bytes(bytes),
                    DetailPart::text(" declared"),
                ]),
                None => row,
            }
        },
        |(_, (count, _))| *count,
        |first, last, mean| {
            let (from, to) = (levels[first].0, levels[last].0);
            KeyValueRow::new(format!("Levels {from}–{to}"), Value::count(mean))
                .with_icon(DATA_FILE)
                .with_detail_parts(mean_of(last - first + 1, "levels"))
        },
    );
    picture(TITLE, DATA_FILE, KeyValuesLayout::Bars, rows)
}
/// The Manifests page's picture: the records each declared manifest adds and
/// deletes, each opening its captured records, or its declaration when the
/// body was not captured.
fn manifest_counts(i: &Inspection) -> Option<Block> {
    let declared = i
        .lists
        .iter()
        .enumerate()
        .flat_map(|(list_ordinal, list)| {
            list.entries
                .iter()
                .enumerate()
                .map(move |(entry_ordinal, entry)| (list_ordinal, list, entry_ordinal, entry))
        })
        .collect::<Vec<_>>();
    if declared.is_empty() {
        return None;
    }
    let records = |adds: i64, deletes: i64| {
        u64::try_from(adds)
            .ok()
            .zip(u64::try_from(deletes).ok())
            .and_then(|(adds, deletes)| adds.checked_add(deletes))
    };
    let rows = bars(
        &declared,
        |n, (list_ordinal, list, entry_ordinal, entry)| {
            let target = i
                .manifests
                .iter()
                .find(|capture| {
                    capture.list == *list_ordinal && capture.list_entry == *entry_ordinal
                })
                .map_or_else(
                    || PageRequest {
                        section: Section::Manifests,
                        member: Some(list.member as u32),
                        item: Some(*entry_ordinal as u32),
                        ..Default::default()
                    },
                    |capture| PageRequest {
                        section: Section::Manifests,
                        member: Some(capture.member as u32),
                        ..Default::default()
                    },
                );
            let row = KeyValueRow::new(
                format!("Manifest #{n}"),
                bar_count(records(entry.num_added_files, entry.num_deleted_files)),
            )
            .with_icon(MANIFEST)
            .with_link(LinkTarget::deferred(descriptor(i, &target)));
            // The caption states both declarations only when each is exact.
            let exact = |count: i64| count.unsigned_abs() <= MAX_EXACT_INTEGER;
            if exact(entry.num_added_files) && exact(entry.num_deleted_files) {
                row.with_detail_parts(vec![
                    DetailPart::number(entry.num_added_files as f64),
                    DetailPart::text(" ADD · "),
                    DetailPart::number(entry.num_deleted_files as f64),
                    DetailPart::text(" DELETE"),
                ])
            } else {
                row
            }
        },
        |(_, _, _, entry)| records(entry.num_added_files, entry.num_deleted_files).unwrap_or(0),
        |first, last, mean| {
            KeyValueRow::new(format!("Manifests #{first}–#{last}"), bar_count(Some(mean)))
                .with_icon(MANIFEST)
                .with_detail_parts(mean_of(last - first + 1, "manifests"))
        },
    );
    let layout = if declared.len() <= 16 {
        KeyValuesLayout::Bars
    } else {
        KeyValuesLayout::Series
    };
    Some(picture(
        "Declared records per manifest",
        MANIFEST,
        layout,
        rows,
    ))
}
/// What kind of table the selected schema declares and how it keys, buckets
/// and stores its records (D24): declared values only, as Delta's declared
/// table states its own. A primary-key table also states its keys and merge
/// engine; an append table has neither.
fn declared_table(schema: &Schema) -> Block {
    let option = |name: &str| {
        schema
            .options
            .get(name)
            .map_or_else(|| Value::absent("not declared"), |value| cell(value))
    };
    let keys = |keys: &[String]| cell(&keys.join(", "));
    let primary = !schema.primary_keys.is_empty();
    let mut rows = vec![
        key(
            "Table kind",
            Value::text(if primary { "Primary key" } else { "Append" }),
        )
        .lead(),
    ];
    if primary {
        rows.push(key("Primary keys", keys(&schema.primary_keys)));
    }
    rows.push(key(
        "Partition keys",
        if schema.partition_keys.is_empty() {
            Value::absent("not partitioned")
        } else {
            keys(&schema.partition_keys)
        },
    ));
    rows.push(key("Bucket", option("bucket")));
    rows.push(key("File format", option("file.format")));
    if primary {
        rows.push(key("Merge engine", option("merge-engine")));
    }
    rows.push(key("Deletion vectors", option("deletion-vectors.enabled")));
    let mut block = facts(
        "Declared table",
        rows,
        false,
        BlockProvenance::DecoderNative,
    );
    if let Block::KeyValues { tool, .. } = &mut block {
        *tool = Some(BlockTool::Properties);
    }
    block
}

pub(super) fn overview(
    i: &Inspection,
    overview: &DocumentOverviewV1,
    preview: Preview<'_>,
) -> Page {
    let r = request(Section::Overview);
    let metadata_bytes = i
        .members
        .iter()
        .map(|member| member.bytes.len() as u64)
        .sum();
    let schema = i.schema();
    let active = &i.files.active_indices;
    // The active files' declared sizes; one no entry states exactly leaves
    // the whole unstated rather than undercounted.
    let declared = active.iter().try_fold(0u64, |sum, &index| {
        sum.checked_add(u64::try_from(i.entries.get(index)?.file.file_size).ok()?)
    });
    let snapshot = match &i.snapshot {
        Some(snapshot) => key(
            "Snapshot",
            Value::link(
                snapshot.id.to_string(),
                LinkTarget::DeferredPage {
                    page: Box::new(descriptor(i, &request(Section::Snapshot))),
                },
            ),
        )
        .with_detail(format!("{} commit", snapshot.commit_kind)),
        None => key(
            "Snapshot",
            Value::absent("No Snapshot was present at capture"),
        )
        .with_detail("Selected at capture"),
    };
    let mut fields = request(Section::Schema);
    fields.member = Some(i.schemas[0].member as u32);
    let mut result = page(
        i,
        &r,
        vec![
            facts(
                "Table",
                vec![
                    snapshot.with_icon(COMMIT),
                    key(
                        "Data files",
                        Value::link(
                            active.len().to_string(),
                            LinkTarget::DeferredPage {
                                page: Box::new(descriptor(i, &request(Section::Files))),
                            },
                        ),
                    )
                    .with_icon(DATA_FILE)
                    .with_detail(format!(
                        "{} ADD · {} DELETE declared",
                        i.files.observed_adds, i.files.observed_deletes
                    )),
                    key(
                        "Declared data bytes",
                        declared.map_or_else(
                            || Value::absent("An active entry declares no exact size"),
                            bytes,
                        ),
                    )
                    .with_icon(DATA_FILE)
                    .with_detail("Declared by the active files"),
                    key(
                        "Schema fields",
                        Value::link(
                            schema.fields.len().to_string(),
                            LinkTarget::DeferredPage {
                                page: Box::new(descriptor(i, &fields)),
                            },
                        ),
                    )
                    .with_icon(SCHEMA)
                    .with_detail(format!("Schema {}", schema.id)),
                ],
                true,
                BlockProvenance::DecoderNative,
            ),
            level_files(i),
            properties(
                "Source",
                vec![
                    key("Table root", Value::path(&overview.source_path)).trace(),
                    key("Revision", Value::revision(&overview.source_revision)).trace(),
                ],
            ),
            declared_table(schema),
            properties(
                "Open account",
                vec![
                    key("Captured members", Value::count(i.members.len() as u64)),
                    key("Original metadata bytes", bytes(metadata_bytes)),
                    key(
                        "Decoded metadata block bytes",
                        bytes(i.decoded_bytes as u64),
                    ),
                ],
            ),
        ],
    );
    result.breadcrumbs = Vec::new();
    // What the Open could not settle is the table's, so the Properties Tool
    // states it with the table's other properties (D19).
    result.blocks.extend(open_caveats(&overview.warnings));
    match preview {
        Ok(columns) => {
            let operation = OperationRef::with_request("paimon.preview", json!({}));
            result.actions.push(Value::icon_link(
                "Preview data",
                LinkTarget::rows(operation.clone()),
                PREVIEW,
            ));
            result.blocks.push(Block::Rows {
                title: Some("Logical table rows".into()),
                operation,
                columns_hint: (!columns.is_empty()).then(|| columns.to_vec()),
                tool: None,
                icon: Some(PREVIEW.into()),
                tone: None,
                provenance: None,
            });
        }
        Err(withheld) => result.blocks.push(properties(
            "Rows",
            vec![key(withheld.reads(), Value::absent(withheld.reason()))],
        )),
    }
    // The landing page is about the table, so its cards draw the table's mark.
    for block in &mut result.blocks {
        if let Block::KeyValues {
            icon: Some(card), ..
        } = block
            && card == CARD
        {
            *card = TARGET.into();
        }
    }
    result
}

pub(super) fn open(
    i: &Inspection,
    overview: &DocumentOverviewV1,
    preview: Preview<'_>,
) -> Result<InspectionDocumentV1, AdapterFailure> {
    let mut pages = vec![self::overview(i, overview, preview)];
    let mut nodes = vec![OutlineNode {
        id: "paimon-overview-node".into(),
        label: "Overview".into(),
        icon: Some(TARGET.into()),
        page_id: Some("overview".into()),
        ..Default::default()
    }];
    for section in [
        Section::Schema,
        Section::Snapshot,
        Section::Manifests,
        Section::Files,
        Section::Index,
        Section::Raw,
    ] {
        let r = request(section);
        pages.push(deferred(i, &r));
        let total = population(i, section);
        let lazy = !matches!(section, Section::Snapshot) && total > 0;
        let (_, label, icon) = self::section(section);
        nodes.push(OutlineNode {
            id: format!("{}-node", identity(&r)),
            label: label.into(),
            icon: Some(icon.into()),
            deferred_page: Some(descriptor(i, &r)),
            count: Some(total as u64),
            more: lazy.then(|| {
                let mut next = r.clone();
                next.outline = true;
                operation(&next)
            }),
            ..Default::default()
        });
    }
    let document = InspectionDocumentV1::new(
        source_title(&overview.source_name, "Paimon table"),
        nodes,
        pages,
    );
    document
        .validate()
        .map_err(|error| AdapterFailure::new("invalidDocument", error.code))?;
    Ok(document)
}

fn population(i: &Inspection, section: Section) -> usize {
    match section {
        Section::Overview => 1,
        Section::Schema => i.schemas.len(),
        Section::Snapshot => usize::from(i.snapshot.is_some()),
        Section::Manifests => i.manifests.len(),
        Section::Files => i.files.active_indices.len(),
        Section::Index => i.indexes.len(),
        Section::Raw => i.members.len(),
    }
}

pub(super) fn outline(
    i: &Inspection,
    request: &PageRequest,
) -> Result<(Vec<OutlineNode>, Option<OperationRef>), AdapterFailure> {
    if !request.outline
        || request.member.is_some()
        || request.item.is_some()
        || request.field.is_some()
        || request.raw_offset != 0
    {
        return Err(failure("paimon-outline-request"));
    }
    let total = population(i, request.section);
    let begin = start(request.offset, total)?;
    let end = (begin + WINDOW).min(total);
    let mut nodes = Vec::new();
    for ordinal in begin..end {
        let mut child = request.clone();
        child.outline = false;
        child.offset = 0;
        match request.section {
            Section::Schema => child.member = Some(i.schemas[ordinal].member as u32),
            Section::Manifests => child.member = Some(i.manifests[ordinal].member as u32),
            Section::Files => child.item = Some(i.files.active_indices[ordinal] as u32),
            Section::Index => child.member = Some(i.indexes[ordinal].member as u32),
            Section::Raw => child.member = Some(ordinal as u32),
            _ => return Err(failure("paimon-outline-section")),
        }
        // A row reads as the page it opens is titled (D22).
        nodes.push(OutlineNode {
            id: format!("{}-node", identity(&child)),
            label: title(i, &child),
            icon: Some(level_icon(i, &child).into()),
            deferred_page: Some(descriptor(i, &child)),
            ..Default::default()
        });
    }
    let more = (end < total).then(|| {
        let mut next = request.clone();
        next.offset = end as u32;
        operation(&next)
    });
    Ok((nodes, more))
}

/// Gives a deeper page Parquet's layer grammar (D26, ADR-0177, ADR-0158): its
/// figures first when it states none, and its declarations that offer no
/// way on in the Properties Tool. A window of captured bytes or decoded text
/// already opens with its own figures.
fn compose(i: &Inspection, request: &PageRequest, page: &mut Page) {
    let stated = page.blocks.iter().any(|block| {
        matches!(
            block,
            Block::KeyValues {
                layout: Some(KeyValuesLayout::Metrics),
                ..
            }
        )
    });
    if !stated && let Some(figures) = figures(i, request) {
        page.blocks.insert(0, figures);
    }
    for block in &mut page.blocks {
        if let Block::KeyValues {
            layout: None,
            tool: tool @ None,
            rows,
            ..
        } = block
            && !rows
                .iter()
                .any(|row| matches!(row.value, Value::Link { .. }))
        {
            *tool = Some(BlockTool::Properties);
        }
    }
}

/// One figure: its reading, its mark and the caption saying what it counts.
fn figure(label: &str, value: Value, icon: &str, detail: &str) -> KeyValueRow {
    key(label, value).with_icon(icon).with_detail(detail)
}

/// A deeper page's figures, by what it lists or states; none for a window of
/// captured bytes or decoded text, which states its own.
fn figures(i: &Inspection, request: &PageRequest) -> Option<Block> {
    let count = |n: usize| Value::count(n as u64);
    let (title, rows) = match (
        request.section,
        request.member,
        request.item,
        request.field.as_deref(),
    ) {
        (Section::Snapshot, None, None, None) => (
            "Snapshot",
            vec![
                figure(
                    "Snapshot",
                    i.snapshot.as_ref().map_or_else(
                        || Value::absent("No Snapshot was present at capture"),
                        |snapshot| exact(snapshot.id),
                    ),
                    COMMIT,
                    "Selected at capture",
                ),
                figure(
                    "Data files",
                    count(i.files.active_indices.len()),
                    DATA_FILE,
                    "Active in the Snapshot",
                ),
                figure(
                    "Schema",
                    exact(i.schema().id),
                    SCHEMA,
                    "Selected by the Snapshot",
                ),
            ],
        ),
        (Section::Schema, None, None, None) => (
            "Schemas",
            vec![
                figure(
                    "Captured schemas",
                    count(i.schemas.len()),
                    SCHEMA,
                    "Read by this Open",
                ),
                figure(
                    "Selected schema",
                    exact(i.schema().id),
                    SCHEMA,
                    "Read by the Snapshot",
                ),
            ],
        ),
        (Section::Schema, Some(member), Some(item), None) => {
            let schema = &i
                .schemas
                .iter()
                .find(|captured| captured.member == member as usize)?
                .schema;
            let field = schema.fields.get(item as usize)?;
            (
                "Field",
                vec![
                    figure(
                        "Field ID",
                        exact(i64::from(field.id)),
                        SCHEMA,
                        "Declared by the schema",
                    ),
                    figure(
                        "Position",
                        count(item as usize),
                        SCHEMA,
                        "Among the top-level fields",
                    ),
                ],
            )
        }
        (Section::Schema, Some(member), None, Some("options")) => {
            let schema = &i
                .schemas
                .iter()
                .find(|captured| captured.member == member as usize)?
                .schema;
            (
                "Options",
                vec![figure(
                    "Options",
                    count(schema.options.len()),
                    SCHEMA,
                    "Declared by the schema",
                )],
            )
        }
        (Section::Manifests, None, None, None) => (
            "Manifests",
            vec![
                figure(
                    "Manifest lists",
                    count(i.lists.len()),
                    MANIFEST,
                    "Read for the Snapshot",
                ),
                figure(
                    "Listed manifests",
                    count(i.lists.iter().map(|list| list.entries.len()).sum()),
                    MANIFEST,
                    "Declared by the lists",
                ),
                figure(
                    "Captured manifests",
                    count(i.manifests.len()),
                    MANIFEST,
                    "Read by this Open",
                ),
            ],
        ),
        (Section::Manifests, Some(member), Some(item), None) => {
            if let Some(list) = i.lists.iter().find(|list| list.member == member as usize) {
                let entry = list.entries.get(item as usize)?;
                (
                    "Manifest list record",
                    vec![
                        figure(
                            "Declared manifest bytes",
                            declared_bytes(entry.file_size),
                            MANIFEST,
                            "Of the manifest it lists",
                        ),
                        figure(
                            "Added files",
                            exact(entry.num_added_files),
                            DATA_FILE,
                            "Declared by the record",
                        ),
                        figure(
                            "Deleted files",
                            exact(entry.num_deleted_files),
                            DATA_FILE,
                            "Declared by the record",
                        ),
                    ],
                )
            } else {
                let capture = i
                    .manifests
                    .iter()
                    .find(|capture| capture.member == member as usize)?;
                file_figures(i.entries.get(capture.entries.start + item as usize)?)
            }
        }
        (Section::Files, None, Some(item), None) => file_figures(i.entries.get(item as usize)?),
        (Section::Index, None, None, None) => (
            "Index manifests",
            vec![
                figure(
                    "Index manifests",
                    count(i.indexes.len()),
                    MANIFEST,
                    "Read for the Snapshot",
                ),
                figure(
                    "Index entries",
                    count(i.indexes.iter().map(|index| index.entries.len()).sum()),
                    MANIFEST,
                    "Declared by them",
                ),
            ],
        ),
        (Section::Raw, None, None, None) => (
            "Captured metadata",
            vec![
                figure(
                    "Captured members",
                    count(i.members.len()),
                    BYTES,
                    "Read by this Open",
                ),
                figure(
                    "Original metadata bytes",
                    bytes(
                        i.members
                            .iter()
                            .map(|member| member.bytes.len() as u64)
                            .sum(),
                    ),
                    BYTES,
                    "As captured",
                ),
            ],
        ),
        _ => return None,
    };
    Some(facts(title, rows, true, BlockProvenance::DecoderNative))
}

/// A data file's figures, as its manifest entry declares them.
fn file_figures(entry: &ManifestEntry) -> (&'static str, Vec<KeyValueRow>) {
    (
        "Data file",
        vec![
            figure(
                "Declared file bytes",
                declared_bytes(entry.file.file_size),
                DATA_FILE,
                "Declared by its entry",
            ),
            figure(
                "Declared rows",
                if entry.file.row_count < 0 {
                    Value::absent("not declared")
                } else {
                    exact(entry.file.row_count)
                },
                DATA_FILE,
                "Before any deletion or merge",
            ),
            figure(
                "Level",
                exact(i64::from(entry.file.level)),
                DATA_FILE,
                "Of the LSM tree",
            ),
            figure(
                "Bucket",
                exact(i64::from(entry.bucket)),
                DATA_FILE,
                "Declared by its entry",
            ),
        ],
    )
}

/// `footer` gives a held data file's link to its Parquet footer pages, by its
/// manifest entry ordinal, or `None` when the entry is not a held data file.
/// `file_rows` says whether each held file's page offers its own rows: an
/// append table whose Preview is admitted.
pub(super) fn project(
    i: &Inspection,
    overview: &DocumentOverviewV1,
    request: &PageRequest,
    preview: Preview<'_>,
    footer: &dyn Fn(usize) -> Option<Value>,
    file_rows: bool,
) -> Result<Page, AdapterFailure> {
    if request.outline {
        return Err(failure("paimon-page-request"));
    }
    let mut result = match request.section {
        Section::Overview => {
            if request.member.is_some()
                || request.item.is_some()
                || request.field.is_some()
                || request.offset != 0
                || request.raw_offset != 0
            {
                return Err(failure("paimon-overview-request"));
            }
            Ok(self::overview(i, overview, preview))
        }
        Section::Schema => schema_page(i, request),
        Section::Snapshot => snapshot_page(i, request, preview),
        Section::Manifests => manifests_page(i, request),
        Section::Files => files_page(i, request, footer, file_rows),
        Section::Index => index_page(i, request),
        Section::Raw => raw_page(i, request),
    }?;
    // A deeper page reads as Parquet's layer pages do (D26).
    if request.section != Section::Overview {
        compose(i, request, &mut result);
    }
    // A page's cards draw its level's mark, not the placeholder (D22).
    if request.section != Section::Overview {
        let icon = level_icon(i, request);
        for block in &mut result.blocks {
            if let Block::KeyValues {
                icon: Some(card), ..
            }
            | Block::Table {
                icon: Some(card), ..
            } = block
                && card == CARD
            {
                *card = icon.into();
            }
        }
    }
    result
        .validate()
        .map_err(|error| AdapterFailure::new("invalidDocument", error.code))?;
    Ok(result)
}

fn schema_capture(
    i: &Inspection,
    member: u32,
) -> Result<&super::input::SchemaCapture, AdapterFailure> {
    i.schemas
        .iter()
        .find(|schema| schema.member == member as usize)
        .ok_or_else(|| failure("paimon-schema-member"))
}
fn field_table(i: &Inspection, request: &PageRequest, fields: &[(&str, &str)]) -> Block {
    let rows = fields
        .iter()
        .map(|(field, label)| {
            vec![
                Value::text(*label),
                link(i, &field_request(request, field), "Complete value"),
            ]
        })
        .collect();
    table(
        i,
        "Complete retained field values",
        vec![
            column("field", "Field", ValueKind::Text),
            column("value", "Read", ValueKind::Link),
        ],
        rows,
        fields.len(),
        &PageRequest {
            offset: 0,
            ..request.clone()
        },
    )
}
fn schema_page(i: &Inspection, request: &PageRequest) -> Result<Page, AdapterFailure> {
    let Some(member) = request.member else {
        if request.item.is_some() || request.field.is_some() || request.raw_offset != 0 {
            return Err(failure("paimon-schema-request"));
        }
        let begin = start(request.offset, i.schemas.len())?;
        let rows = i
            .schemas
            .iter()
            .skip(begin)
            .take(WINDOW)
            .map(|captured| {
                let mut next = self::request(Section::Schema);
                next.member = Some(captured.member as u32);
                vec![
                    link(i, &next, format!("Schema {}", captured.schema.id)),
                    exact(captured.schema.id),
                    exact(i64::from(captured.schema.version)),
                    Value::count(captured.schema.fields.len() as u64),
                    link(i, &raw_request(captured.member), "Captured JSON"),
                ]
            })
            .collect();
        return Ok(page(
            i,
            request,
            vec![table(
                i,
                "Captured schema declarations",
                vec![
                    column("schema", "Schema", ValueKind::Link),
                    column("id", "Schema ID", ValueKind::Number),
                    column("version", "JSON version", ValueKind::Number),
                    column("fields", "Top-level fields", ValueKind::Number),
                    column("raw", "Source", ValueKind::Link),
                ],
                rows,
                i.schemas.len(),
                request,
            )],
        ));
    };
    let capture = schema_capture(i, member)?;
    let schema = &capture.schema;
    if let Some(field) = request.field.as_deref() {
        let value: Cow<'_, [u8]> = match field {
            "comment" => Cow::Borrowed(
                schema
                    .comment
                    .as_deref()
                    .ok_or_else(|| failure("paimon-schema-comment"))?
                    .as_bytes(),
            ),
            "partitionKeys" => Cow::Owned(json_bytes(&schema.partition_keys)?),
            "primaryKeys" => Cow::Owned(json_bytes(&schema.primary_keys)?),
            "options" => return schema_options(i, schema, request),
            "option" => {
                let ordinal = request.item.ok_or_else(|| failure("paimon-option"))? as usize;
                let (_, value) = schema
                    .options
                    .iter()
                    .nth(ordinal)
                    .ok_or_else(|| failure("paimon-option"))?;
                Cow::Borrowed(value.as_bytes())
            }
            "fieldType" | "fieldDescription" => {
                let field = schema
                    .fields
                    .get(request.item.ok_or_else(|| failure("paimon-schema-field"))? as usize)
                    .ok_or_else(|| failure("paimon-schema-field"))?;
                match request.field.as_deref() {
                    Some("fieldDescription") => Cow::Borrowed(
                        field
                            .description
                            .as_deref()
                            .ok_or_else(|| failure("paimon-field-description"))?
                            .as_bytes(),
                    ),
                    _ => match &field.logical_type {
                        LogicalType::Scalar(text) => Cow::Borrowed(text.as_bytes()),
                        LogicalType::Constructed(value) => Cow::Owned(json_bytes(&value)?),
                    },
                }
            }
            _ => return Err(failure("paimon-schema-field-window")),
        };
        return code_window(
            i,
            request,
            &value,
            "Decoded schema declaration value; captured source JSON is available separately",
            BlockProvenance::DecoderNative,
        );
    }
    if request.raw_offset != 0 {
        return Err(failure("paimon-schema-window"));
    }
    if let Some(item) = request.item {
        if request.offset != 0 {
            return Err(failure("paimon-schema-field-window"));
        }
        let field = schema
            .fields
            .get(item as usize)
            .ok_or_else(|| failure("paimon-schema-field"))?;
        let mut rows = vec![
            key("Schema ID", exact(schema.id)),
            key("Field ID", exact(i64::from(field.id))),
            key("Name", cell(&field.name)),
            key("Type", type_value(&field.logical_type)).lead(),
            key(
                "Complete type declaration",
                link(i, &field_request(request, "fieldType"), "Declared JSON"),
            ),
        ];
        rows.push(key(
            "Description",
            if field.description.is_some() {
                link(
                    i,
                    &field_request(request, "fieldDescription"),
                    "Complete declared description",
                )
            } else {
                Value::absent("not declared")
            },
        ));
        let mut result = page(
            i,
            request,
            vec![facts(
                "Field declaration",
                rows,
                false,
                BlockProvenance::DecoderNative,
            )],
        );
        result.actions.push(link(
            i,
            &raw_request(capture.member),
            "Captured schema JSON",
        ));
        return Ok(result);
    }
    let begin = start(request.offset, schema.fields.len())?;
    let rows = schema
        .fields
        .iter()
        .enumerate()
        .skip(begin)
        .take(WINDOW)
        .map(|(ordinal, field)| {
            let mut detail = request.clone();
            detail.offset = 0;
            detail.item = Some(ordinal as u32);
            vec![
                link(i, &detail, format!("Field #{ordinal}")),
                exact(i64::from(field.id)),
                cell(&field.name),
                type_value(&field.logical_type),
            ]
        })
        .collect();
    let mut options = request.clone();
    options.offset = 0;
    options.field = Some("options".into());
    let mut result = page(
        i,
        request,
        vec![
            facts(
                "Schema",
                vec![
                    key("Schema ID", exact(schema.id))
                        .with_detail(format!("JSON version {}", schema.version)),
                    key("Top-level fields", Value::count(schema.fields.len() as u64))
                        .with_detail("Declared in order"),
                    key(
                        "Highest field ID",
                        exact(i64::from(schema.highest_field_id)),
                    )
                    .with_detail("Across every declared field"),
                    key("Declared timestamp", timestamp(schema.time_millis)).with_detail("UTC"),
                ],
                true,
                BlockProvenance::DecoderNative,
            ),
            table(
                i,
                "Field declarations",
                vec![
                    column("field", "Field", ValueKind::Link),
                    column("id", "Field ID", ValueKind::Number),
                    column("name", "Name", ValueKind::Text),
                    column("type", "Declared type", ValueKind::Type),
                ],
                rows,
                schema.fields.len(),
                request,
            ),
            facts(
                "Table declarations",
                vec![
                    key(
                        "Partition keys",
                        link(
                            i,
                            &field_request(request, "partitionKeys"),
                            "Complete declared key order",
                        ),
                    ),
                    key(
                        "Primary keys",
                        link(
                            i,
                            &field_request(request, "primaryKeys"),
                            "Complete declared key order",
                        ),
                    ),
                    key("Options", link(i, &options, "Declared option values")),
                    key(
                        "Comment",
                        if schema.comment.is_some() {
                            link(i, &field_request(request, "comment"), "Complete comment")
                        } else {
                            Value::absent("not declared")
                        },
                    ),
                ],
                false,
                BlockProvenance::DecoderNative,
            ),
        ],
    );
    result.actions.push(link(
        i,
        &raw_request(capture.member),
        "Captured schema JSON",
    ));
    Ok(result)
}
fn schema_options(
    i: &Inspection,
    schema: &Schema,
    request: &PageRequest,
) -> Result<Page, AdapterFailure> {
    if request.item.is_some() || request.raw_offset != 0 {
        return Err(failure("paimon-schema-options-window"));
    }
    let begin = start(request.offset, schema.options.len())?;
    let rows = schema
        .options
        .iter()
        .enumerate()
        .skip(begin)
        .take(WINDOW)
        .map(|(ordinal, (name, value))| {
            let mut detail = request.clone();
            detail.offset = 0;
            detail.item = Some(ordinal as u32);
            detail.field = Some("option".into());
            vec![
                cell(name),
                cell(value),
                link(i, &detail, "Complete decoded value"),
            ]
        })
        .collect();
    Ok(page(
        i,
        request,
        vec![table(
            i,
            "Declared schema options",
            vec![
                column("option", "Option", ValueKind::Text),
                column("value", "Declared value", ValueKind::Text),
                column("full", "Read", ValueKind::Link),
            ],
            rows,
            schema.options.len(),
            request,
        )],
    ))
}

fn snapshot_page(
    i: &Inspection,
    request: &PageRequest,
    preview: Preview<'_>,
) -> Result<Page, AdapterFailure> {
    if request.member.is_some() || request.item.is_some() || request.offset != 0 {
        return Err(failure("paimon-snapshot-request"));
    }
    let Some(snapshot) = &i.snapshot else {
        if request.field.is_some() || request.raw_offset != 0 {
            return Err(failure("paimon-no-snapshot"));
        }
        return Ok(page(
            i,
            request,
            vec![facts(
                "Snapshot selection",
                vec![
                    key(
                        "Snapshot",
                        Value::absent("No Snapshot was present at capture"),
                    ),
                    key("Selected Schema", exact(i.schema().id)),
                ],
                false,
                BlockProvenance::ObservedRead,
            )],
        ));
    };
    if let Some(field) = request.field.as_deref() {
        let value: Cow<'_, [u8]> = match field {
            "commitUser" => Cow::Borrowed(snapshot.commit_user.as_bytes()),
            "commitKind" => Cow::Borrowed(snapshot.commit_kind.as_bytes()),
            "properties" => Cow::Owned(json_bytes(&snapshot.properties)?),
            "logOffsets" => Cow::Owned(json_bytes(&snapshot.log_offsets)?),
            "uuid" => Cow::Borrowed(
                snapshot
                    .uuid
                    .as_deref()
                    .ok_or_else(|| failure("paimon-snapshot-uuid"))?
                    .as_bytes(),
            ),
            "writerVersion" => Cow::Borrowed(
                snapshot
                    .writer_version
                    .as_deref()
                    .ok_or_else(|| failure("paimon-snapshot-writer"))?
                    .as_bytes(),
            ),
            _ => return Err(failure("paimon-snapshot-field")),
        };
        return code_window(
            i,
            request,
            &value,
            "Decoded Snapshot declaration value; original JSON is captured separately",
            BlockProvenance::DecoderNative,
        );
    }
    if request.raw_offset != 0 {
        return Err(failure("paimon-snapshot-window"));
    }
    let mut rows = vec![
        key("Snapshot ID", exact(snapshot.id)),
        key("Schema ID", exact(snapshot.schema_id)),
        key("JSON version", exact(i64::from(snapshot.version))),
        key("Commit kind", cell(&snapshot.commit_kind)),
        key("Commit user", cell(&snapshot.commit_user)),
        key("Commit identifier", exact(snapshot.commit_identifier)),
        key("Declared timestamp", timestamp(snapshot.time_millis)),
        key(
            "Declared physical total records",
            optional(snapshot.total_record_count),
        ),
        key(
            "Declared physical delta records (signed)",
            optional(snapshot.delta_record_count),
        ),
        key(
            "Declared changelog records",
            optional(snapshot.changelog_record_count),
        ),
        key("Next row ID", optional(snapshot.next_row_id)),
        key("Watermark", optional(snapshot.watermark)),
        // Open counts no logical rows (D2); Preview reads them when it can.
        key(
            "Logical table rows",
            Value::absent(preview.map_or_else(Withheld::reason, |_| {
                "Not counted; Preview reads them".to_owned()
            })),
        ),
        key(
            "Base manifest list",
            cell(&snapshot.base_manifest_list.name),
        ),
        key(
            "Declared base-list bytes",
            optional_bytes(snapshot.base_manifest_list.declared_size),
        ),
        key(
            "Delta manifest list",
            cell(&snapshot.delta_manifest_list.name),
        ),
        key(
            "Declared delta-list bytes",
            optional_bytes(snapshot.delta_manifest_list.declared_size),
        ),
        key(
            "Changelog manifest list",
            snapshot
                .changelog_manifest_list
                .as_ref()
                .map_or_else(|| Value::absent("not declared"), |value| cell(&value.name)),
        ),
        key(
            "Index manifest",
            snapshot
                .index_manifest
                .as_deref()
                .map_or_else(|| Value::absent("not declared"), cell),
        ),
        key(
            "Statistics reference",
            snapshot
                .statistics
                .as_deref()
                .map_or_else(|| Value::absent("not declared or not captured"), cell),
        ),
    ];
    rows.push(key(
        "Snapshot UUID",
        snapshot
            .uuid
            .as_deref()
            .map_or_else(|| Value::absent("not declared"), cell),
    ));
    rows.push(key(
        "Declared changelog-list bytes",
        snapshot.changelog_manifest_list.as_ref().map_or_else(
            || Value::absent("not declared"),
            |reference| optional_bytes(reference.declared_size),
        ),
    ));
    rows.push(key(
        "Writer version",
        snapshot
            .writer_version
            .as_deref()
            .map_or_else(|| Value::absent("not declared"), cell),
    ));
    let mut result = page(
        i,
        request,
        vec![
            facts(
                "Selected Snapshot declarations",
                rows,
                false,
                BlockProvenance::DecoderNative,
            ),
            field_table(
                i,
                request,
                &[
                    ("commitUser", "Commit user"),
                    ("commitKind", "Commit kind"),
                    ("properties", "Properties"),
                    ("logOffsets", "Log offsets"),
                ],
            ),
        ],
    );
    if let Some(member) = i.snapshot_member {
        result
            .actions
            .push(link(i, &raw_request(member), "Captured Snapshot JSON"));
    }
    Ok(result)
}

fn manifest_capture(
    i: &Inspection,
    member: u32,
) -> Result<&super::input::ManifestCapture, AdapterFailure> {
    let mut captures = i
        .manifests
        .iter()
        .filter(|capture| capture.member == member as usize);
    let capture = captures
        .next()
        .ok_or_else(|| failure("paimon-manifest-member"))?;
    if captures.next().is_some() {
        return Err(failure("paimon-ambiguous-manifest-member"));
    }
    Ok(capture)
}
fn manifest_records<'a>(
    i: &'a Inspection,
    capture: &super::input::ManifestCapture,
) -> Result<&'a [ManifestEntry], AdapterFailure> {
    let records = if capture.role == ListRole::Changelog {
        &i.changelog_entries
    } else {
        &i.entries
    };
    records
        .get(capture.entries.clone())
        .ok_or_else(|| failure("paimon-manifest-record-range"))
}
fn entry_columns() -> Vec<TableColumn> {
    vec![
        column("entry", "Record", ValueKind::Link),
        column("kind", "Kind", ValueKind::Text),
        column("file", "Declared file", ValueKind::Text),
        column("schema", "File Schema ID", ValueKind::Number),
        column("level", "Level", ValueKind::Number),
        column("rows", "Declared physical records", ValueKind::Number),
        column("minSeq", "Min sequence", ValueKind::Number),
        column("maxSeq", "Max sequence", ValueKind::Number),
    ]
}
fn entry_row(
    i: &Inspection,
    entry: &ManifestEntry,
    detail: &PageRequest,
    ordinal: usize,
) -> Vec<Value> {
    vec![
        link(i, detail, format!("Record #{ordinal}")),
        Value::text(kind(entry.kind)),
        cell(&entry.file.file_name),
        exact(entry.file.schema_id),
        exact(i64::from(entry.file.level)),
        exact(entry.file.row_count),
        exact(entry.file.min_sequence_number),
        exact(entry.file.max_sequence_number),
    ]
}
fn manifests_page(i: &Inspection, request: &PageRequest) -> Result<Page, AdapterFailure> {
    let Some(member) = request.member else {
        if request.item.is_some() || request.field.is_some() || request.raw_offset != 0 {
            return Err(failure("paimon-manifests-request"));
        }
        let total = i.lists.iter().map(|list| list.entries.len()).sum();
        let begin = start(request.offset, total)?;
        let rows = i
            .lists
            .iter()
            .enumerate()
            .flat_map(|(list_ordinal, list)| {
                list.entries
                    .iter()
                    .enumerate()
                    .map(move |(entry_ordinal, entry)| (list_ordinal, list, entry_ordinal, entry))
            })
            .skip(begin)
            .take(WINDOW)
            .map(|(list_ordinal, list, entry_ordinal, entry)| {
                let captured = i.manifests.iter().find(|capture| {
                    capture.list == list_ordinal && capture.list_entry == entry_ordinal
                });
                let target = captured.map(|capture| PageRequest {
                    section: Section::Manifests,
                    member: Some(capture.member as u32),
                    ..Default::default()
                });
                let detail = PageRequest {
                    section: Section::Manifests,
                    member: Some(list.member as u32),
                    item: Some(entry_ordinal as u32),
                    ..Default::default()
                };
                vec![
                    link(i, &detail, "Complete list record"),
                    target.as_ref().map_or_else(
                        || Value::absent("Referenced body not captured"),
                        |target| link(i, target, "Manifest records"),
                    ),
                    Value::text(role(list.role)),
                    cell(&entry.file_name),
                    declared_bytes(entry.file_size),
                    exact(entry.num_added_files),
                    exact(entry.num_deleted_files),
                    exact(entry.schema_id),
                    link(i, &raw_request(list.member), "Captured manifest list"),
                ]
            })
            .collect();
        let mut blocks = Vec::new();
        blocks.extend(manifest_counts(i));
        blocks.push(table(
            i,
            "Manifest-list declarations",
            vec![
                column("declaration", "Declaration", ValueKind::Link),
                column("records", "Body", ValueKind::Link),
                column("role", "List role", ValueKind::Text),
                column("name", "Declared manifest", ValueKind::Text),
                column("size", "Declared bytes", ValueKind::Bytes),
                column("adds", "Declared ADDs", ValueKind::Number),
                column("deletes", "Declared DELETEs", ValueKind::Number),
                column("schema", "Schema ID", ValueKind::Number),
                column("source", "Source", ValueKind::Link),
            ],
            rows,
            total,
            request,
        ));
        return Ok(page(i, request, blocks));
    };
    if let Some((ordinal, list)) = i
        .lists
        .iter()
        .enumerate()
        .find(|(_, list)| list.member == member as usize)
    {
        return list_capture_page(i, ordinal, list, request);
    }
    let capture = manifest_capture(i, member)?;
    let records = manifest_records(i, capture)?;
    if let Some(item) = request.item {
        let entry = records
            .get(item as usize)
            .ok_or_else(|| failure("paimon-manifest-item"))?;
        return entry_page(
            i,
            entry,
            request,
            Some(capture.member),
            capture.role == ListRole::Changelog,
            None,
            None,
        );
    }
    if request.field.is_some() || request.raw_offset != 0 {
        return Err(failure("paimon-manifest-window"));
    }
    let begin = start(request.offset, records.len())?;
    let rows = records
        .iter()
        .enumerate()
        .skip(begin)
        .take(WINDOW)
        .map(|(ordinal, entry)| {
            let mut detail = request.clone();
            detail.item = Some(ordinal as u32);
            detail.offset = 0;
            entry_row(i, entry, &detail, ordinal)
        })
        .collect();
    let mut result = page(
        i,
        request,
        vec![
            facts(
                "Captured manifest",
                vec![
                    key("Role", Value::text(role(capture.role))).with_detail("Manifest list role"),
                    key("Retained records", Value::count(records.len() as u64))
                        .with_detail("Records this manifest declares"),
                ],
                true,
                BlockProvenance::DecoderNative,
            ),
            table(
                i,
                "Manifest records",
                entry_columns(),
                rows,
                records.len(),
                request,
            ),
        ],
    );
    result.actions.push(link(
        i,
        &raw_request(capture.member),
        "Captured original OCF",
    ));
    Ok(result)
}
fn files_page(
    i: &Inspection,
    request: &PageRequest,
    footer: &dyn Fn(usize) -> Option<Value>,
    file_rows: bool,
) -> Result<Page, AdapterFailure> {
    if request.member.is_some() {
        return Err(failure("paimon-files-request"));
    }
    if let Some(item) = request.item {
        if !i.files.active_indices.contains(&(item as usize)) {
            return Err(failure("paimon-active-file"));
        }
        let entry = i
            .entries
            .get(item as usize)
            .ok_or_else(|| failure("paimon-active-file"))?;
        let member = i
            .manifests
            .iter()
            .find(|capture| {
                capture.role != ListRole::Changelog && capture.entries.contains(&(item as usize))
            })
            .map(|capture| capture.member);
        let footer = footer(item as usize);
        // A held append file offers its own rows beside its footer.
        let rows = (file_rows && footer.is_some()).then(|| self::file_rows(item));
        return entry_page(i, entry, request, member, false, footer, rows);
    }
    if request.field.is_some() || request.raw_offset != 0 {
        return Err(failure("paimon-files-window"));
    }
    let begin = start(request.offset, i.files.active_indices.len())?;
    let mut rows = Vec::new();
    for &ordinal in i.files.active_indices.iter().skip(begin).take(WINDOW) {
        let entry = i
            .entries
            .get(ordinal)
            .ok_or_else(|| failure("paimon-active-file-index"))?;
        let mut detail = request.clone();
        detail.offset = 0;
        detail.item = Some(ordinal as u32);
        let mut row = entry_row(i, entry, &detail, ordinal);
        // A held file opens its footer from the listing too (D21).
        row.push(footer(ordinal).unwrap_or_else(|| Value::absent("Not held by this Open")));
        rows.push(row);
    }
    let mut columns = entry_columns();
    columns.push(column("footer", "Footer", ValueKind::Link));
    Ok(page(
        i,
        request,
        vec![
            facts(
                "Data files",
                vec![
                    key(
                        "Active files",
                        Value::count(i.files.active_indices.len() as u64),
                    )
                    .with_detail("ADDs no DELETE retires"),
                    key("Observed ADDs", Value::count(i.files.observed_adds as u64))
                        .with_detail("Declared by the captured manifests"),
                    key(
                        "Observed DELETEs",
                        Value::count(i.files.observed_deletes as u64),
                    )
                    .with_detail("Declared by the captured manifests"),
                ],
                true,
                BlockProvenance::DecoderNative,
            ),
            // The files it lists, by the bytes each declares (D26).
            file_sizes(i),
            table(
                i,
                "Active data-file declarations",
                columns,
                rows,
                i.files.active_indices.len(),
                request,
            ),
        ],
    ))
}

fn stats_field<'a>(
    stats: Option<&'a BinaryTableStats>,
    which: &str,
) -> Result<Cow<'a, [u8]>, AdapterFailure> {
    let stats = stats.ok_or_else(|| failure("paimon-statistics-not-declared"))?;
    match which {
        "Min" => Ok(Cow::Borrowed(&stats.min_values)),
        "Max" => Ok(Cow::Borrowed(&stats.max_values)),
        "NullCounts" => Ok(Cow::Owned(json_bytes(&stats.null_counts)?)),
        _ => Err(failure("paimon-statistics-field")),
    }
}
fn entry_field<'a>(entry: &'a ManifestEntry, field: &str) -> Result<Cow<'a, [u8]>, AdapterFailure> {
    let file = &entry.file;
    match field {
        "partition" => Ok(Cow::Borrowed(&entry.partition)),
        "fileName" => Ok(Cow::Borrowed(file.file_name.as_bytes())),
        "minKey" => Ok(Cow::Borrowed(&file.min_key)),
        "maxKey" => Ok(Cow::Borrowed(&file.max_key)),
        "keyStatsMin" | "keyStatsMax" | "keyStatsNullCounts" => stats_field(
            file.key_stats.as_ref(),
            field
                .strip_prefix("keyStats")
                .ok_or_else(|| failure("paimon-statistics-field"))?,
        ),
        "valueStatsMin" | "valueStatsMax" | "valueStatsNullCounts" => stats_field(
            file.value_stats.as_ref(),
            field
                .strip_prefix("valueStats")
                .ok_or_else(|| failure("paimon-statistics-field"))?,
        ),
        "extraFiles" => Ok(Cow::Owned(json_bytes(&file.extra_files)?)),
        "embeddedIndex" => {
            Ok(Cow::Borrowed(file.embedded_index.as_deref().ok_or_else(
                || failure("paimon-embedded-index-not-declared"),
            )?))
        }
        "externalPath" => Ok(Cow::Borrowed(
            file.external_path
                .as_deref()
                .ok_or_else(|| failure("paimon-external-path-not-declared"))?
                .as_bytes(),
        )),
        "valueStatsCols" => Ok(Cow::Owned(json_bytes(&file.value_stats_cols)?)),
        "writeCols" => Ok(Cow::Owned(json_bytes(&file.write_cols)?)),
        "writeColsSequences" => Ok(Cow::Owned(json_bytes(&file.write_cols_sequences)?)),
        _ => Err(failure("paimon-file-field")),
    }
}
/// A manifest entry's declarations; `footer` links a held data file to its
/// Parquet footer, and `rows` reads its own rows.
fn entry_page(
    i: &Inspection,
    entry: &ManifestEntry,
    request: &PageRequest,
    member: Option<usize>,
    changelog: bool,
    footer: Option<Value>,
    rows: Option<OperationRef>,
) -> Result<Page, AdapterFailure> {
    if request.offset != 0 {
        return Err(failure("paimon-file-detail-window"));
    }
    if let Some(field) = request.field.as_deref() {
        let value = entry_field(entry, field)?;
        return code_window(
            i,
            request,
            &value,
            "Complete decoded manifest field; opaque BinaryRow/index bytes are not decoded values",
            BlockProvenance::DecoderNative,
        );
    }
    if request.raw_offset != 0 {
        return Err(failure("paimon-file-detail-window"));
    }
    let file = &entry.file;
    let mut fields = vec![
        ("partition", "Partition BinaryRow bytes"),
        ("fileName", "Declared file name"),
        ("minKey", "Minimum key BinaryRow bytes"),
        ("maxKey", "Maximum key BinaryRow bytes"),
        ("extraFiles", "Extra-file identity array"),
    ];
    if file.key_stats.is_some() {
        fields.extend([
            ("keyStatsMin", "Key statistics minimum BinaryRow bytes"),
            ("keyStatsMax", "Key statistics maximum BinaryRow bytes"),
            (
                "keyStatsNullCounts",
                "Key statistics null-count declarations",
            ),
        ]);
    }
    if file.value_stats.is_some() {
        fields.extend([
            ("valueStatsMin", "Value statistics minimum BinaryRow bytes"),
            ("valueStatsMax", "Value statistics maximum BinaryRow bytes"),
            (
                "valueStatsNullCounts",
                "Value statistics null-count declarations",
            ),
        ]);
    }
    if file.embedded_index.is_some() {
        fields.push(("embeddedIndex", "Embedded index bytes"));
    }
    if file.external_path.is_some() {
        fields.push(("externalPath", "External path declaration"));
    }
    if file.value_stats_cols.is_some() {
        fields.push(("valueStatsCols", "Value-statistics column declarations"));
    }
    if file.write_cols.is_some() {
        fields.push(("writeCols", "Write-column declarations"));
    }
    if file.write_cols_sequences.is_some() {
        fields.push(("writeColsSequences", "Per-column sequence declarations"));
    }
    let mut result = page(
        i,
        request,
        vec![
            facts(
                "Manifest data-file declaration",
                vec![
                    key("Record version", exact(i64::from(entry.version))),
                    key("Kind", Value::text(kind(entry.kind))),
                    key(
                        "Collection",
                        Value::text(if changelog {
                            "Changelog"
                        } else {
                            "Snapshot base/delta"
                        }),
                    ),
                    key("Bucket", exact(i64::from(entry.bucket))),
                    key(
                        "Declared total buckets",
                        exact(i64::from(entry.total_buckets)),
                    ),
                    key("File Schema ID", exact(file.schema_id)),
                    key("Level", exact(i64::from(file.level))),
                    key("Declared bytes", declared_bytes(file.file_size)),
                    key("Raw physical-record declaration", exact(file.row_count)),
                    key("Declared delete records", optional(file.delete_row_count)),
                    key("Minimum sequence", exact(file.min_sequence_number)),
                    key("Maximum sequence", exact(file.max_sequence_number)),
                    key(
                        "Creation time",
                        file.creation_time_millis
                            .map_or_else(|| Value::absent("not declared"), timestamp),
                    ),
                    key(
                        "File source code",
                        file.file_source.map_or_else(
                            || Value::absent("not declared"),
                            |value| exact(i64::from(value)),
                        ),
                    ),
                    key("First row ID", optional(file.first_row_id)),
                    key("Partition bytes", bytes(entry.partition.len() as u64)),
                ],
                false,
                BlockProvenance::DecoderNative,
            ),
            field_table(i, request, &fields),
        ],
    );
    if let Some(rows) = rows {
        result.actions.push(Value::icon_link(
            "Preview data",
            LinkTarget::rows(rows.clone()),
            PREVIEW,
        ));
        result.blocks.push(Block::Rows {
            title: Some("Rows of this data file".into()),
            operation: rows,
            columns_hint: None,
            tool: None,
            icon: Some(PREVIEW.into()),
            tone: None,
            provenance: None,
        });
    }
    if let Some(member) = member {
        result.actions.push(link(
            i,
            &raw_request(member),
            "Captured original manifest OCF",
        ));
    }
    if let Some(footer) = footer {
        result.actions.push(footer);
    }
    Ok(result)
}

fn index_capture(
    i: &Inspection,
    member: u32,
) -> Result<&super::input::IndexCapture, AdapterFailure> {
    i.indexes
        .iter()
        .find(|capture| capture.member == member as usize)
        .ok_or_else(|| failure("paimon-index-member"))
}
fn index_fields<'a>(
    entry: &'a IndexManifestEntry,
    field: &str,
) -> Result<Cow<'a, [u8]>, AdapterFailure> {
    match field {
        "partition" => Ok(Cow::Borrowed(&entry.partition)),
        "fileName" => Ok(Cow::Borrowed(entry.file_name.as_bytes())),
        "indexType" => Ok(Cow::Borrowed(entry.index_type.as_bytes())),
        "externalPath" => Ok(Cow::Borrowed(
            entry
                .external_path
                .as_deref()
                .ok_or_else(|| failure("paimon-index-external-path"))?
                .as_bytes(),
        )),
        "dvRanges" => {
            let ranges = entry
                .deletion_vector_ranges
                .as_ref()
                .map(|ranges| DvRanges(ranges));
            Ok(Cow::Owned(json_bytes(&ranges)?))
        }
        "globalFieldIds" => Ok(Cow::Owned(json_bytes(
            &entry
                .global_index
                .as_ref()
                .ok_or_else(|| failure("paimon-global-index"))?
                .extra_field_ids,
        )?)),
        "globalIndexMeta" => Ok(Cow::Borrowed(
            entry
                .global_index
                .as_ref()
                .and_then(|global| global.index_meta.as_deref())
                .ok_or_else(|| failure("paimon-global-index-meta"))?,
        )),
        "globalSourceMeta" => Ok(Cow::Borrowed(
            entry
                .global_index
                .as_ref()
                .and_then(|global| global.source_meta.as_deref())
                .ok_or_else(|| failure("paimon-global-source-meta"))?,
        )),
        _ => Err(failure("paimon-index-field")),
    }
}
fn index_page(i: &Inspection, request: &PageRequest) -> Result<Page, AdapterFailure> {
    let Some(member) = request.member else {
        if request.item.is_some() || request.field.is_some() || request.raw_offset != 0 {
            return Err(failure("paimon-index-request"));
        }
        let begin = start(request.offset, i.indexes.len())?;
        let rows = i
            .indexes
            .iter()
            .enumerate()
            .skip(begin)
            .take(WINDOW)
            .map(|(ordinal, capture)| {
                let mut detail = self::request(Section::Index);
                detail.member = Some(capture.member as u32);
                vec![
                    link(i, &detail, format!("Index manifest #{ordinal}")),
                    Value::count(capture.entries.len() as u64),
                    link(i, &raw_request(capture.member), "Captured OCF"),
                ]
            })
            .collect();
        return Ok(page(
            i,
            request,
            vec![table(
                i,
                "Captured index manifests",
                vec![
                    column("index", "Index manifest", ValueKind::Link),
                    column("records", "Retained records", ValueKind::Number),
                    column("source", "Source", ValueKind::Link),
                ],
                rows,
                i.indexes.len(),
                request,
            )],
        ));
    };
    let capture = index_capture(i, member)?;
    let Some(item) = request.item else {
        if request.field.is_some() || request.raw_offset != 0 {
            return Err(failure("paimon-index-window"));
        }
        let begin = start(request.offset, capture.entries.len())?;
        let rows = capture
            .entries
            .iter()
            .enumerate()
            .skip(begin)
            .take(WINDOW)
            .map(|(ordinal, entry)| {
                let mut detail = request.clone();
                detail.offset = 0;
                detail.item = Some(ordinal as u32);
                vec![
                    link(i, &detail, format!("Index record #{ordinal}")),
                    Value::text(kind(entry.kind)),
                    cell(&entry.index_type),
                    cell(&entry.file_name),
                    declared_bytes(entry.file_size),
                    exact(entry.row_count),
                ]
            })
            .collect();
        let mut result = page(
            i,
            request,
            vec![table(
                i,
                "Index records",
                vec![
                    column("entry", "Record", ValueKind::Link),
                    column("kind", "Kind", ValueKind::Text),
                    column("type", "Declared index type", ValueKind::Text),
                    column("name", "Declared file", ValueKind::Text),
                    column("bytes", "Declared bytes", ValueKind::Bytes),
                    column("rows", "Declared records", ValueKind::Number),
                ],
                rows,
                capture.entries.len(),
                request,
            )],
        );
        result.actions.push(link(
            i,
            &raw_request(capture.member),
            "Captured index manifest OCF",
        ));
        return Ok(result);
    };
    let entry = capture
        .entries
        .get(item as usize)
        .ok_or_else(|| failure("paimon-index-item"))?;
    if let Some(field) = request.field.as_deref() {
        if request.offset != 0 {
            return Err(failure("paimon-index-field-window"));
        }
        let value = index_fields(entry, field)?;
        return code_window(
            i,
            request,
            &value,
            "Complete decoded index declaration field; binary values remain opaque",
            BlockProvenance::DecoderNative,
        );
    }
    if request.raw_offset != 0 {
        return Err(failure("paimon-index-item-window"));
    }
    let mut facts_rows = vec![
        key("Record version", exact(i64::from(entry.version))),
        key("Kind", Value::text(kind(entry.kind))),
        key("Bucket", exact(i64::from(entry.bucket))),
        key("Index type", cell(&entry.index_type)),
        key("Declared file bytes", declared_bytes(entry.file_size)),
        key("Declared record count", exact(entry.row_count)),
        key(
            "DV range slots",
            entry.deletion_vector_ranges.as_ref().map_or_else(
                || Value::absent("not declared"),
                |ranges| Value::count(ranges.len() as u64),
            ),
        ),
    ];
    if let Some(global) = &entry.global_index {
        facts_rows.extend([
            key("Global row-range start", exact(global.row_range_start)),
            key("Global row-range end", exact(global.row_range_end)),
            key(
                "Global index field ID",
                exact(i64::from(global.index_field_id)),
            ),
        ]);
    }
    let mut fields = vec![
        ("partition", "Partition BinaryRow bytes"),
        ("fileName", "Declared index file name"),
        ("indexType", "Declared index type"),
        ("dvRanges", "Complete DV range declarations"),
    ];
    if entry.external_path.is_some() {
        fields.push(("externalPath", "External path declaration"));
    }
    if let Some(global) = &entry.global_index {
        fields.push(("globalFieldIds", "Global extra field-ID declarations"));
        if global.index_meta.is_some() {
            fields.push(("globalIndexMeta", "Opaque global index metadata"));
        }
        if global.source_meta.is_some() {
            fields.push(("globalSourceMeta", "Opaque global source metadata"));
        }
    }
    let mut blocks = vec![facts(
        "Index-file declaration",
        facts_rows,
        false,
        BlockProvenance::DecoderNative,
    )];
    if let Some(ranges) = &entry.deletion_vector_ranges {
        let begin = start(request.offset, ranges.len())?;
        let rows = ranges
            .iter()
            .enumerate()
            .skip(begin)
            .take(WINDOW)
            .map(|(ordinal, range)| match range {
                None => vec![
                    Value::count(ordinal as u64),
                    Value::absent("null range item"),
                    Value::absent("null range item"),
                    Value::absent("null range item"),
                    Value::absent("null range item"),
                ],
                // A range is a byte span of the index file (D22).
                Some(range) => vec![
                    Value::count(ordinal as u64),
                    cell(&range.data_file_name),
                    declared_bytes(range.offset.into()),
                    declared_bytes(range.length.into()),
                    optional(range.cardinality),
                ],
            })
            .collect();
        blocks.push(table(
            i,
            "Declared deletion-vector ranges",
            vec![
                column("ordinal", "Slot", ValueKind::Number),
                column("file", "Declared data file", ValueKind::Text),
                column("offset", "Declared byte offset", ValueKind::Bytes),
                column("length", "Declared bytes", ValueKind::Bytes),
                column(
                    "cardinality",
                    "Declared deleted positions",
                    ValueKind::Number,
                ),
            ],
            rows,
            ranges.len(),
            request,
        ));
    } else if request.offset != 0 {
        return Err(failure("paimon-index-range-window"));
    }
    blocks.push(field_table(i, request, &fields));
    let mut result = page(i, request, blocks);
    result.actions.push(link(
        i,
        &raw_request(capture.member),
        "Captured original index manifest OCF",
    ));
    Ok(result)
}

fn member_kind(kind: &MemberKind) -> &'static str {
    match kind {
        MemberKind::LatestHint => "Discovery hint",
        MemberKind::Snapshot => "Snapshot JSON",
        MemberKind::Schema => "Schema JSON",
        MemberKind::ManifestList => "Manifest-list OCF",
        MemberKind::Manifest => "Manifest OCF",
        MemberKind::IndexManifest => "Index-manifest OCF",
    }
}
fn raw_page(i: &Inspection, request: &PageRequest) -> Result<Page, AdapterFailure> {
    if request.item.is_some() || request.field.is_some() {
        return Err(failure("paimon-raw-request"));
    }
    let Some(member) = request.member else {
        if request.raw_offset != 0 {
            return Err(failure("paimon-raw-list-window"));
        }
        let begin = start(request.offset, i.members.len())?;
        let rows = i
            .members
            .iter()
            .enumerate()
            .skip(begin)
            .take(WINDOW)
            .map(|(ordinal, member)| {
                vec![
                    link(
                        i,
                        &raw_request(ordinal),
                        format!("Metadata member #{ordinal}"),
                    ),
                    cell(&member.relative),
                    Value::text(member_kind(&member.kind)),
                    Value::bytes(member.bytes.len() as u64),
                ]
            })
            .collect();
        return Ok(page(
            i,
            request,
            vec![table(
                i,
                "Original captured metadata members",
                vec![
                    column("member", "Read", ValueKind::Link),
                    column("relative", "Relative source member", ValueKind::Text),
                    column("role", "Captured role", ValueKind::Text),
                    column("bytes", "Captured bytes", ValueKind::Bytes),
                ],
                rows,
                i.members.len(),
                request,
            )],
        ));
    };
    if request.offset != 0 {
        return Err(failure("paimon-raw-member-window"));
    }
    let member = i.members.get(member as usize).ok_or_else(|| {
        failure("paimon-raw-member").with_static_developer_detail(
            "The requested Paimon metadata member is outside the retained capture",
        )
    })?;
    let mut result = code_window(
        i,
        request,
        &member.bytes,
        "Original captured metadata bytes",
        BlockProvenance::SourceArtifact,
    )?;
    result.blocks.push(properties(
        "Captured member",
        vec![
            key("Relative member", Value::path(&member.relative)),
            key("Role", Value::text(member_kind(&member.kind))),
            key("Captured bytes", bytes(member.bytes.len() as u64)),
            key("Observed file bytes", bytes(member.witness.length)),
            key(
                "Observed device",
                Value::text(member.witness.device.to_string()),
            ),
            key(
                "Observed inode",
                Value::text(member.witness.inode.to_string()),
            ),
        ],
    ));
    Ok(result)
}

#[cfg(test)]
#[path = "document_tests.rs"]
mod tests;

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct DvRange<'a> {
    data_file_name: &'a str,
    offset: i32,
    length: i32,
    cardinality: Option<i64>,
}
struct DvRanges<'a>(&'a [Option<prisena_paimon::normalize::DeletionVectorRange>]);
impl Serialize for DvRanges<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.0.len()))?;
        for range in self.0 {
            let value = range.as_ref().map(|range| DvRange {
                data_file_name: &range.data_file_name,
                offset: range.offset,
                length: range.length,
                cardinality: range.cardinality,
            });
            sequence.serialize_element(&value)?;
        }
        sequence.end()
    }
}

fn list_capture_page(
    i: &Inspection,
    ordinal: usize,
    list: &super::input::ListCapture,
    request: &PageRequest,
) -> Result<Page, AdapterFailure> {
    let Some(item) = request.item else {
        if request.field.is_some() || request.raw_offset != 0 {
            return Err(failure("paimon-list-request"));
        }
        let begin = start(request.offset, list.entries.len())?;
        let rows = list
            .entries
            .iter()
            .enumerate()
            .skip(begin)
            .take(WINDOW)
            .map(|(item, entry)| {
                let mut detail = request.clone();
                detail.item = Some(item as u32);
                detail.offset = 0;
                vec![
                    link(i, &detail, format!("List record #{item}")),
                    cell(&entry.file_name),
                    declared_bytes(entry.file_size),
                    exact(entry.num_added_files),
                    exact(entry.num_deleted_files),
                    exact(entry.schema_id),
                ]
            })
            .collect();
        return Ok(page(
            i,
            request,
            vec![table(
                i,
                "Complete manifest-list declarations",
                vec![
                    column("record", "Record", ValueKind::Link),
                    column("name", "Declared manifest", ValueKind::Text),
                    column("bytes", "Declared bytes", ValueKind::Bytes),
                    column("adds", "Declared ADDs", ValueKind::Number),
                    column("deletes", "Declared DELETEs", ValueKind::Number),
                    column("schema", "Schema ID", ValueKind::Number),
                ],
                rows,
                list.entries.len(),
                request,
            )],
        ));
    };
    if request.offset != 0 {
        return Err(failure("paimon-list-detail-window"));
    }
    let entry = list
        .entries
        .get(item as usize)
        .ok_or_else(|| failure("paimon-list-item"))?;
    if let Some(field) = request.field.as_deref() {
        let bytes = match field {
            "listFileName" => Cow::Borrowed(entry.file_name.as_bytes()),
            "listExtraFiles" => Cow::Owned(json_bytes(&entry.extra_files)?),
            "listStatsMin" | "listStatsMax" | "listStatsNullCounts" => stats_field(
                entry.partition_stats.as_ref(),
                field
                    .strip_prefix("listStats")
                    .ok_or_else(|| failure("paimon-list-statistics"))?,
            )?,
            _ => return Err(failure("paimon-list-field")),
        };
        return code_window(
            i,
            request,
            &bytes,
            "Complete decoded manifest-list field; captured source is available separately",
            BlockProvenance::DecoderNative,
        );
    }
    if request.raw_offset != 0 {
        return Err(failure("paimon-list-detail-window"));
    }
    let mut fields = vec![("listFileName", "Declared manifest filename")];
    if entry.extra_files.is_some() {
        fields.push(("listExtraFiles", "Extra-file declarations"));
    }
    if entry.partition_stats.is_some() {
        fields.extend([
            (
                "listStatsMin",
                "Partition-statistics minimum BinaryRow bytes",
            ),
            (
                "listStatsMax",
                "Partition-statistics maximum BinaryRow bytes",
            ),
            (
                "listStatsNullCounts",
                "Partition-statistics null-count declarations",
            ),
        ]);
    }
    let rows = vec![
        key("Record version", exact(i64::from(entry.version))),
        key("List role", Value::text(role(list.role))),
        key("Declared manifest bytes", declared_bytes(entry.file_size)),
        key("Declared added files", exact(entry.num_added_files)),
        key("Declared deleted files", exact(entry.num_deleted_files)),
        key("Manifest Schema ID", exact(entry.schema_id)),
        key("Minimum bucket", optional(entry.min_bucket.map(i64::from))),
        key("Maximum bucket", optional(entry.max_bucket.map(i64::from))),
        key("Minimum level", optional(entry.min_level.map(i64::from))),
        key("Maximum level", optional(entry.max_level.map(i64::from))),
        key("Minimum row ID", optional(entry.min_row_id)),
        key("Maximum row ID", optional(entry.max_row_id)),
        key(
            "Declared total buckets",
            optional(entry.total_buckets.map(i64::from)),
        ),
        key(
            "Partition statistics",
            if entry.partition_stats.is_some() {
                Value::text("Opaque original BinaryRow bytes and declared null counts retained")
            } else {
                Value::absent("not declared")
            },
        ),
        key(
            "Extra files",
            entry.extra_files.as_ref().map_or_else(
                || Value::absent("not declared"),
                |files| Value::count(files.len() as u64),
            ),
        ),
    ];
    let mut result = page(
        i,
        request,
        vec![
            facts(
                "Complete manifest-list record",
                rows,
                false,
                BlockProvenance::DecoderNative,
            ),
            field_table(i, request, &fields),
        ],
    );
    result.actions.push(link(
        i,
        &raw_request(list.member),
        "Captured manifest-list OCF",
    ));
    if let Some(manifest) = i
        .manifests
        .iter()
        .find(|manifest| manifest.list == ordinal && manifest.list_entry == item as usize)
    {
        let detail = PageRequest {
            section: Section::Manifests,
            member: Some(manifest.member as u32),
            ..Default::default()
        };
        result
            .actions
            .push(link(i, &detail, "Captured manifest records"));
    }
    Ok(result)
}
