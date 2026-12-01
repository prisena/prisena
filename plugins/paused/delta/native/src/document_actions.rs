//! Original captured action navigation and declared CDF inventory. No source I/O.
//! A checkpoint state is never relabelled as an earlier JSON commit. CDF payload
//! declarations do not establish file existence, readable rows or a SQL table.
use super::{document_projection::Model, log_version::LogVersion};
use prisena_delta::{DeltaActionKind, DeltaCdfEnablement, DeltaCommit, DeltaInspection};
use prisena_format_worker_runtime::AdapterFailure;
use prisena_model::document::{
    Block, BlockProvenance, BlockTool, Breadcrumb, InspectionDocumentV1, KeyValueRow,
    KeyValuesLayout, LinkTarget, MAX_TEXT_BYTES, OperationRef, OutlineNode, Page, PageDescriptor,
    TableColumn, Value, ValueKind,
};
use serde::Deserialize;
use serde_json::Value as Json;

const WINDOW: usize = 100;
const RAW: usize = 8 * 1024;
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ActionsRequest {
    pub version: Option<LogVersion>,
    pub ordinal: Option<u32>,
    #[serde(default)]
    pub offset: u32,
}
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CdfRequest {
    #[serde(default)]
    pub offset: u32,
}
fn invalid(subject: &'static str) -> AdapterFailure {
    AdapterFailure::new("invalidWindow", subject)
}
fn text(m: &mut Model<'_>, s: &str) -> Result<Value, AdapterFailure> {
    if s.len() > MAX_TEXT_BYTES
        || s.chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return absent(m, "Original value is in the captured action source");
    }
    Ok(Value::Text {
        value: m.text(s)?,
        mark: None,
    })
}
fn absent(m: &mut Model<'_>, s: &str) -> Result<Value, AdapterFailure> {
    Ok(Value::Absent { reason: m.text(s)? })
}
fn integer(m: &mut Model<'_>, n: u64) -> Result<Value, AdapterFailure> {
    Ok(Value::Text {
        value: m.formatted(format_args!("{n}"))?,
        mark: None,
    })
}
fn count(n: usize) -> Value {
    Value::Number {
        value: n as f64,
        of: None,
    }
}
fn operation(
    m: &mut Model<'_>,
    function: &str,
    request: Json,
) -> Result<OperationRef, AdapterFailure> {
    Ok(OperationRef {
        function_id: m.text(function)?,
        request,
    })
}
fn request(
    m: &mut Model<'_>,
    version: Option<u64>,
    ordinal: Option<usize>,
    offset: usize,
) -> Result<Json, AdapterFailure> {
    match (version, ordinal) {
        (Some(v), Some(o)) => {
            let v = Json::String(m.formatted(format_args!("{v}"))?);
            let o = m.json_number(o as u64)?;
            let at = m.json_number(offset as u64)?;
            m.json_object([("version", v), ("ordinal", o), ("offset", at)])
        }
        (v, None) => {
            let at = m.json_number(offset as u64)?;
            if let Some(v) = v {
                let v = Json::String(m.formatted(format_args!("{v}"))?);
                m.json_object([("version", v), ("offset", at)])
            } else {
                m.json_object([("offset", at)])
            }
        }
        (None, Some(_)) => Err(invalid("delta-action-identity")),
    }
}
/// The change data feed draws the changelog mark; captured actions are files.
fn icon(kind: &str) -> &'static str {
    if kind == "Change data feed" {
        "changelog"
    } else {
        "dataFile"
    }
}
/// The page's trail: under its listing when it has one, ending with itself.
fn crumbs(
    m: &mut Model<'_>,
    parent: Option<&str>,
    title: &str,
    own: &str,
) -> Result<Vec<Breadcrumb>, AdapterFailure> {
    let mut crumbs = m.vec(1 + usize::from(parent.is_some()))?;
    if let Some(parent) = parent {
        crumbs.push(Breadcrumb::with_icon(m.text(parent)?, m.text("dataFile")?));
    }
    crumbs.push(Breadcrumb::with_icon(m.text(title)?, m.text(own)?));
    Ok(crumbs)
}
fn page(
    m: &mut Model<'_>,
    id: String,
    title: String,
    kind: &str,
    blocks: Vec<Block>,
) -> Result<Page, AdapterFailure> {
    Ok(Page {
        id,
        icon: Some(m.text(icon(kind))?),
        kind: Some(m.text(kind)?),
        breadcrumbs: crumbs(
            m,
            (kind == "Captured action").then_some("Actions"),
            &title,
            icon(kind),
        )?,
        title,
        tags: Vec::new(),
        actions: Vec::new(),
        blocks,
        load: None,
        detail: None,
    })
}
fn descriptor(
    m: &mut Model<'_>,
    version: Option<u64>,
    ordinal: Option<usize>,
    offset: usize,
) -> Result<PageDescriptor, AdapterFailure> {
    let id = match (version, ordinal) {
        (Some(v), Some(o)) => m.formatted(format_args!("action-{v}-{o}-byte-{offset}"))?,
        _ => m.text("actions")?,
    };
    let (title, kind) = match (version, ordinal) {
        (Some(v), Some(o)) => (
            m.formatted(format_args!("Version {v} · action {o}"))?,
            "Captured action",
        ),
        _ => (m.text("Actions")?, "Actions"),
    };
    let req = request(m, version, ordinal, offset)?;
    Ok(PageDescriptor {
        id,
        icon: Some(m.text("dataFile")?),
        kind: Some(m.text(kind)?),
        // A listing row's link keeps one crumb within the row's payments;
        // the page it opens states its whole trail once delivered.
        breadcrumbs: crumbs(m, None, &title, "dataFile")?,
        title,
        load: operation(m, "delta.actions", req)?,
    })
}
fn link(m: &mut Model<'_>, version: u64, ordinal: usize) -> Result<Value, AdapterFailure> {
    let d = descriptor(m, Some(version), Some(ordinal), 0)?;
    Ok(Value::Link {
        label: m.text("Captured action")?,
        target: LinkTarget::DeferredPage { page: m.boxed(d)? },
        icon: None,
        mark: None,
    })
}
fn columns<const N: usize>(
    m: &mut Model<'_>,
    spec: [(&str, &str, ValueKind); N],
) -> Result<Vec<TableColumn>, AdapterFailure> {
    let mut out = m.vec(N)?;
    for (id, label, kind) in spec {
        out.push(TableColumn {
            id: m.text(id)?,
            label: m.text(label)?,
            kind,
            tone: None,
            level: None,
        });
    }
    Ok(out)
}
fn facts(m: &mut Model<'_>, title: &str, rows: Vec<KeyValueRow>) -> Result<Block, AdapterFailure> {
    Ok(Block::KeyValues {
        title: Some(m.text(title)?),
        rows,
        layout: None,
        tool: None,
        icon: None,
        tone: None,
        provenance: Some(BlockProvenance::SourceArtifact),
    })
}
fn fact(m: &mut Model<'_>, label: &str, value: Value) -> Result<KeyValueRow, AdapterFailure> {
    Ok(KeyValueRow::new(m.text(label)?, value))
}
/// A page's subject facts, which the Properties Tool states (ADR-0158).
fn properties(
    m: &mut Model<'_>,
    title: &str,
    rows: Vec<KeyValueRow>,
) -> Result<Block, AdapterFailure> {
    let mut block = facts(m, title, rows)?;
    if let Block::KeyValues { tool, .. } = &mut block {
        *tool = Some(BlockTool::Properties);
    }
    Ok(block)
}
/// A page's figures, which open it (D26, ADR-0177).
fn figures(
    m: &mut Model<'_>,
    title: &str,
    rows: Vec<KeyValueRow>,
) -> Result<Block, AdapterFailure> {
    let mut block = facts(m, title, rows)?;
    if let Block::KeyValues { layout, .. } = &mut block {
        *layout = Some(KeyValuesLayout::Metrics);
    }
    Ok(block)
}
/// One figure: its reading and the caption that says what it counts.
fn figure(
    m: &mut Model<'_>,
    label: &str,
    value: Value,
    detail: &str,
) -> Result<KeyValueRow, AdapterFailure> {
    Ok(fact(m, label, value)?.with_detail(m.text(detail)?))
}
/// The position of one page in its original captured collection.
struct TablePosition {
    offset: usize,
    total: usize,
}
fn table(
    m: &mut Model<'_>,
    title: &str,
    columns: Vec<TableColumn>,
    rows: Vec<Vec<Value>>,
    position: TablePosition,
    function: &str,
    version: Option<u64>,
) -> Result<Block, AdapterFailure> {
    let TablePosition { offset, total } = position;
    let next = offset + rows.len();
    let more = if next < total {
        let req = request(m, version, None, next)?;
        Some(operation(m, function, req)?)
    } else {
        None
    };
    let previous = if offset > 0 {
        let req = request(m, version, None, offset.saturating_sub(WINDOW))?;
        Some(operation(m, function, req)?)
    } else {
        None
    };
    Ok(Block::Table {
        title: Some(m.text(title)?),
        columns,
        rows,
        offset: Some(offset as u64),
        total: Some(total as u64),
        more,
        previous,
        tool: None,
        icon: None,
        tone: None,
        provenance: Some(BlockProvenance::SourceArtifact),
    })
}
fn start(offset: u32, total: usize) -> Result<usize, AdapterFailure> {
    let at = offset as usize;
    if at > total || (at == total && total != 0) {
        Err(invalid("delta-action-window"))
    } else {
        Ok(at)
    }
}
fn history(
    i: &DeltaInspection,
    version: Option<u64>,
) -> Result<impl Iterator<Item = &DeltaCommit>, AdapterFailure> {
    if version.is_some_and(|v| !i.history.iter().any(|c| c.version == v)) {
        return Err(invalid("delta-action-version"));
    }
    Ok(i.history
        .iter()
        .filter(move |c| version.is_none_or(|v| c.version == v)))
}
/// Pure index: no new JSON decoder, source read or reconstructed action bodies.
pub(super) fn actions(
    i: &DeltaInspection,
    own: ActionsRequest,
    m: &mut Model<'_>,
) -> Result<Page, AdapterFailure> {
    if let Some(ordinal) = own.ordinal {
        return detail(
            i,
            own.version
                .ok_or_else(|| invalid("delta-action-identity"))?
                .get(),
            ordinal as usize,
            own.offset,
            m,
        );
    }
    let version = own.version.map(LogVersion::get);
    let total = history(i, version)?.map(|c| c.actions.len()).sum();
    let at = start(own.offset, total)?;
    let end = (at + WINDOW).min(total);
    let mut rows = m.vec(end - at)?;
    for (c, o, a) in history(i, version)?
        .flat_map(|c| c.actions.iter().enumerate().map(move |(o, a)| (c, o, a)))
        .skip(at)
        .take(end - at)
    {
        let mut row = m.vec(7)?;
        row.push(integer(m, c.version)?);
        row.push(count(o));
        row.push(text(m, a.kind.as_str())?);
        row.push(count(a.line));
        row.push(count(a.offset));
        row.push(count(a.len));
        row.push(link(m, c.version, o)?);
        rows.push(row);
    }
    let cols = columns(
        m,
        [
            ("version", "Version", ValueKind::Text),
            ("ordinal", "Ordinal", ValueKind::Number),
            ("kind", "Kind", ValueKind::Text),
            ("line", "Physical line", ValueKind::Number),
            ("offset", "Captured byte", ValueKind::Number),
            ("length", "Action bytes", ValueKind::Number),
            ("action", "Original action", ValueKind::Link),
        ],
    )?;
    let commits = history(i, version)?.count();
    let mut figure_rows = m.vec(2)?;
    figure_rows.push(figure(
        m,
        "Captured actions",
        count(total),
        "In the listed JSON commits",
    )?);
    // A checkpoint's state holds no earlier commit, so the listing starts
    // after it.
    let coverage = match &i.recipe.base {
        Some(base) => m.formatted(format_args!("After checkpoint Version {}", base.version))?,
        None => m.text("From Version 0")?,
    };
    figure_rows.push(fact(m, "JSON commits", count(commits))?.with_detail(coverage));
    let mut blocks = m.vec(2)?;
    blocks.push(figures(m, "Actions", figure_rows)?);
    blocks.push(table(
        m,
        "Captured JSON actions",
        cols,
        rows,
        TablePosition { offset: at, total },
        "delta.actions",
        version,
    )?);
    let id = m.text("actions")?;
    let title = m.text("Actions")?;
    page(m, id, title, "Actions", blocks)
}
fn detail(
    i: &DeltaInspection,
    version: u64,
    ordinal: usize,
    offset: u32,
    m: &mut Model<'_>,
) -> Result<Page, AdapterFailure> {
    let c = i
        .history
        .iter()
        .find(|c| c.version == version)
        .ok_or_else(|| invalid("delta-action-version"))?;
    let a = c
        .actions
        .get(ordinal)
        .ok_or_else(|| invalid("delta-action-ordinal"))?;
    let log = i
        .captured_logs
        .iter()
        .find(|l| l.version == version)
        .ok_or_else(|| invalid("delta-action-log"))?;
    let end = a
        .offset
        .checked_add(a.len)
        .ok_or_else(|| invalid("delta-action-span"))?;
    let bytes = log
        .bytes
        .get(a.offset..end)
        .ok_or_else(|| invalid("delta-action-span"))?;
    let at = start(offset, bytes.len())?;
    if at % RAW != 0 {
        return Err(invalid("delta-action-byte-window"));
    }
    let end = (at + RAW).min(bytes.len());
    let window = &bytes[at..end];
    let mut rows = m.vec(15)?;
    let v = integer(m, version)?;
    rows.push(fact(m, "Version", v)?);
    rows.push(fact(m, "Ordinal", count(ordinal))?);
    let v = text(m, a.kind.as_str())?;
    rows.push(fact(m, "Kind", v)?);
    rows.push(fact(m, "Original physical line", count(a.line))?);
    let v = text(m, &log.relative_path)?;
    rows.push(fact(m, "Captured member", v)?);
    rows.push(fact(m, "Member byte offset", count(a.offset))?);
    rows.push(fact(m, "Original action bytes", count(bytes.len()))?);
    rows.push(fact(m, "Window relative byte offset", count(at))?);
    rows.push(fact(m, "Window source byte start", count(a.offset + at))?);
    rows.push(fact(
        m,
        "Window source byte end (exclusive)",
        count(a.offset + end),
    )?);
    let v = match a.data_change {
        Some(value) => Value::Boolean { value },
        None if a.kind == DeltaActionKind::Remove => {
            absent(m, "Not present as a Boolean; see original source")?
        }
        None => absent(m, "Only materialized for Add/Remove; see original source")?,
    };
    rows.push(fact(m, "dataChange", v)?);
    let v = match a.deletion_vector {
        Some(value) => Value::Boolean { value },
        None => absent(m, "Not an Add or Remove")?,
    };
    rows.push(fact(m, "Deletion vector declared", v)?);
    let v = text(
        m,
        "JSON action source; no payload file is read or validated",
    )?;
    rows.push(fact(m, "Origin", v)?);
    if a.kind == DeltaActionKind::Metadata {
        let v = match c.cdf_configuration_change {
            Some(e) => text(m, enabled_text(e))?,
            None => absent(m, "No current configuration declaration")?,
        };
        rows.push(fact(m, "CDF configuration in this commit", v)?);
        let v = text(m, enabled_text(c.cdf_enabled))?;
        rows.push(fact(m, "Effective CDF state after commit", v)?);
    }
    let mut figure_rows = m.vec(2)?;
    figure_rows.push(figure(
        m,
        "Action bytes",
        count(bytes.len()),
        "Of its captured JSON line",
    )?);
    figure_rows.push(figure(m, "Physical line", count(a.line), "In its commit")?);
    let mut blocks = m.vec(3)?;
    blocks.push(figures(m, "Action", figure_rows)?);
    blocks.push(properties(m, "Original action", rows)?);
    let (language, body) = match std::str::from_utf8(window) {
        Ok(s) => ("json", m.text(s)?),
        Err(_) => ("text", m.hex(window)?),
    };
    let title = if language == "json" {
        "Original captured bytes · UTF-8 JSON window"
    } else {
        "Original captured bytes · continuous hexadecimal window"
    };
    blocks.push(Block::Code {
        title: Some(m.text(title)?),
        language: m.text(language)?,
        text: body,
        tool: None,
        icon: None,
        tone: None,
        provenance: Some(BlockProvenance::SourceArtifact),
    });
    let mut nav = m.vec(2)?;
    if at > 0 {
        let d = descriptor(m, Some(version), Some(ordinal), at.saturating_sub(RAW))?;
        nav.push(Value::Link {
            label: m.text("Previous byte window")?,
            target: LinkTarget::DeferredPage { page: m.boxed(d)? },
            icon: None,
            mark: None,
        });
    }
    if end < bytes.len() {
        let d = descriptor(m, Some(version), Some(ordinal), end)?;
        nav.push(Value::Link {
            label: m.text("Next byte window")?,
            target: LinkTarget::DeferredPage { page: m.boxed(d)? },
            icon: None,
            mark: None,
        });
    }
    let id = m.formatted(format_args!("action-{version}-{ordinal}-byte-{at}"))?;
    // The title its descriptor states, so a link and the page it opens agree.
    let title = m.formatted(format_args!("Version {version} · action {ordinal}"))?;
    let mut out = page(m, id, title, "Captured action", blocks)?;
    out.actions = nav;
    Ok(out)
}
fn enabled_text(e: DeltaCdfEnablement) -> &'static str {
    match e {
        DeltaCdfEnablement::Enabled => "Enabled",
        DeltaCdfEnablement::Disabled => "Disabled",
        DeltaCdfEnablement::Unrecognized => "Unrecognized declaration",
        DeltaCdfEnablement::Unknown => "Not established by captured metadata",
    }
}
/// Historical diagnostics are declarations, not an available CDF reader.
fn historical_refusal(i: &DeltaInspection) -> &'static str {
    let current = DeltaCdfEnablement::from_configuration(&i.metadata.configuration);
    if current != DeltaCdfEnablement::Enabled {
        return match current {
            DeltaCdfEnablement::Disabled if i.history.iter().any(|c| !c.change_data.is_empty()) => {
                "Current metadata does not enable change data feed, although captured CDC actions exist"
            }
            DeltaCdfEnablement::Disabled => "Current metadata does not enable change data feed",
            DeltaCdfEnablement::Unrecognized => {
                "Current change data feed declaration is not a recognized Boolean"
            }
            _ => "Current change data feed state is not established",
        };
    }
    if i.metadata
        .configuration
        .get("delta.columnMapping.mode")
        .and_then(|v| v.as_deref())
        .is_some_and(|v| v != "none")
    {
        return "The pinned official CDF scanner does not support column-mapped CDF tables";
    }
    let Some(first) = i
        .history
        .iter()
        .find(|c| c.cdf_configuration_change == Some(DeltaCdfEnablement::Enabled))
        .map(|c| c.version)
    else {
        return "The enabling metadata action is outside the captured JSON history";
    };
    let mut next = first;
    for c in i.history.iter().filter(|c| c.version >= first) {
        if c.version != next {
            return "Captured JSON history has a gap after the enabling metadata action";
        }
        if c.cdf_enabled != DeltaCdfEnablement::Enabled {
            return "Change data feed is not continuously enabled across the captured candidate range";
        }
        if c.actions.iter().any(|a| {
            matches!(a.kind, DeltaActionKind::Add | DeltaActionKind::Remove)
                && a.data_change.unwrap_or(true)
                && a.deletion_vector == Some(true)
        }) {
            return "A historical dataChange Add or Remove declares a deletion vector outside the pinned CDF reader";
        }
        next = next.saturating_add(1);
    }
    if next != i.version.saturating_add(1) {
        return "Captured JSON history does not reach the selected table version";
    }
    "Captured declarations satisfy the historical range shape; historical Add/Remove/CDC payload sources and the original paid official CDF reader are not admitted"
}
pub(super) fn cdf(
    i: &DeltaInspection,
    own: CdfRequest,
    m: &mut Model<'_>,
) -> Result<Page, AdapterFailure> {
    let total = i.history.iter().map(|c| c.change_data.len()).sum();
    let at = start(own.offset, total)?;
    let end = (at + WINDOW).min(total);
    let mut facts_rows = m.vec(8)?;
    let v = text(
        m,
        enabled_text(DeltaCdfEnablement::from_configuration(
            &i.metadata.configuration,
        )),
    )?;
    facts_rows.push(fact(m, "Current CDF configuration", v)?);
    let v = match i.metadata.configuration.get("delta.enableChangeDataFeed") {
        Some(Some(s)) => text(m, s)?,
        Some(None) => absent(
            m,
            "Null property; not accepted by the current capture parser",
        )?,
        None => absent(m, "Property not declared by current metadata")?,
    };
    facts_rows.push(fact(m, "Declared configuration value", v)?);
    let v = absent(
        m,
        "No admitted historical CDF payload reader; historical CDF rows are unavailable in this local plugin. This is a declaration inventory, not a CDF SQL table",
    )?;
    facts_rows.push(fact(m, "Readable CDF version range", v)?);
    let v = text(m, historical_refusal(i))?;
    facts_rows.push(fact(m, "Range refusal", v)?);
    let v = match (i.history.first(), i.history.last()) {
        (Some(a), Some(b)) => Value::Text {
            value: m.formatted(format_args!("{} through {}", a.version, b.version))?,
            mark: None,
        },
        _ => absent(
            m,
            "No captured JSON commit history; checkpoint state has no earlier commit origins",
        )?,
    };
    facts_rows.push(fact(m, "Captured JSON versions", v)?);
    let v = match i
        .history
        .iter()
        .find(|c| c.cdf_configuration_change == Some(DeltaCdfEnablement::Enabled))
    {
        Some(c) => integer(m, c.version)?,
        None => absent(
            m,
            "No enabling metadata action in the captured JSON history",
        )?,
    };
    facts_rows.push(fact(m, "Captured enabling metadata version", v)?);
    facts_rows.push(fact(m, "Declared CDC actions", count(total))?);
    let v = text(
        m,
        "Declarations only: paths, sizes and partitions are original action values; file existence and contents are not verified. CDF never replaces data and is not a default SQL table",
    )?;
    facts_rows.push(fact(m, "Member evidence", v)?);
    let mut rows = m.vec(end - at)?;
    for (c, d) in i
        .history
        .iter()
        .flat_map(|c| c.change_data.iter().map(move |d| (c, d)))
        .skip(at)
        .take(end - at)
    {
        let line = match &d.origin {
            prisena_delta::DeltaActionOrigin::Json { version: v, line } if *v == c.version => *line,
            _ => return Err(invalid("delta-cdc-origin")),
        };
        let ordinal = c
            .actions
            .iter()
            .position(|a| a.line == line && a.kind == DeltaActionKind::ChangeData)
            .ok_or_else(|| invalid("delta-cdc-action"))?;
        let mut row = m.vec(7)?;
        row.push(integer(m, c.version)?);
        row.push(count(ordinal));
        row.push(text(m, &d.raw_path)?);
        row.push(text(m, &d.relative_path)?);
        row.push(integer(m, d.size)?);
        row.push(count(d.partition_values.len()));
        row.push(link(m, c.version, ordinal)?);
        rows.push(row);
    }
    let cols = columns(
        m,
        [
            ("version", "Version", ValueKind::Text),
            ("ordinal", "Ordinal", ValueKind::Number),
            ("path", "Declared path", ValueKind::Text),
            ("resolved", "Confined relative path", ValueKind::Text),
            ("size", "Declared bytes", ValueKind::Text),
            ("partitions", "Declared partition values", ValueKind::Number),
            ("action", "Original declaration", ValueKind::Link),
        ],
    )?;
    let mut figure_rows = m.vec(2)?;
    figure_rows.push(figure(
        m,
        "Declared CDC actions",
        count(total),
        "In the captured JSON commits",
    )?);
    figure_rows.push(figure(
        m,
        "JSON commits",
        count(i.history.len()),
        "Captured for this Version",
    )?);
    let mut blocks = m.vec(3)?;
    blocks.push(figures(m, "Change data feed", figure_rows)?);
    blocks.push(properties(m, "Change data feed", facts_rows)?);
    blocks.push(table(
        m,
        "Declared CDC members",
        cols,
        rows,
        TablePosition { offset: at, total },
        "delta.cdf",
        None,
    )?);
    let id = m.text("cdf")?;
    let title = m.text("Change data feed")?;
    page(m, id, title, "Change data feed", blocks)
}
/// Original unsealed Open issuer pays every added native model allocation. Keep
/// this guard through the caller's existing original-funded document encoding.
pub(super) fn append_open(
    i: &DeltaInspection,
    document: &mut InspectionDocumentV1,
    m: &mut Model<'_>,
) -> Result<(), AdapterFailure> {
    if document.outline.len() + 2 > document.outline.capacity() {
        let new = document.outline.len() + 2;
        m.pay(
            std::alloc::Layout::array::<OutlineNode>(new)
                .map_err(|_| invalid("delta-outline"))?
                .size(),
        )?;
        document
            .outline
            .try_reserve_exact(new - document.outline.len())
            .map_err(|_| invalid("delta-outline"))?;
    }
    if document.pages.len() + 2 > document.pages.capacity() {
        let new = document.pages.len() + 2;
        m.pay(
            std::alloc::Layout::array::<Page>(new)
                .map_err(|_| invalid("delta-pages"))?
                .size(),
        )?;
        document
            .pages
            .try_reserve_exact(new - document.pages.len())
            .map_err(|_| invalid("delta-pages"))?;
    }
    for (id, title, function, n) in [
        (
            "actions",
            "Actions",
            "delta.actions",
            i.history.iter().map(|c| c.actions.len()).sum::<usize>(),
        ),
        (
            "cdf",
            "Change data feed",
            "delta.cdf",
            i.history.iter().map(|c| c.change_data.len()).sum::<usize>(),
        ),
    ] {
        // New outline identity clones/validation and generic JSON encoding are
        // part of the original Open document source invoice, not a Session or
        // post-seal projection allowance. The returned guard stays live.
        m.pay(id.len() + 2 * super::document_projection::OPEN_VALIDATION_NODE + 128)?;
        document.outline.push(OutlineNode {
            id: m.text(id)?,
            label: m.text(title)?,
            icon: Some(m.text(icon(title))?),
            page_id: Some(m.text(id)?),
            count: Some(n as u64),
            ..Default::default()
        });
        document.pages.push(Page {
            id: m.text(id)?,
            title: m.text(title)?,
            icon: Some(m.text(icon(title))?),
            kind: Some(m.text(title)?),
            breadcrumbs: crumbs(m, None, title, icon(title))?,
            tags: Vec::new(),
            actions: Vec::new(),
            blocks: Vec::new(),
            load: Some(operation(
                m,
                function,
                Json::Object(serde_json::Map::new()),
            )?),
            detail: None,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests;
