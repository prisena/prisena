//! Metadata pages are carried inline by Open. A nonempty frozen COW recipe can
//! offer an explicit Rows operation; no property value grants an I/O reference.
use std::mem::size_of;

use prisena_format_worker_runtime::AdapterFailure;
use prisena_hudi::PropertiesInspection;
use prisena_model::document::{
    Block, BlockProvenance, BlockTool, Breadcrumb, ByteView, DetailPart, DocumentOverviewV1,
    InspectionDocumentV1, KeyValueRow, KeyValuesLayout, LinkTarget, MAX_CODE_BYTES, MAX_ID_BYTES,
    MAX_LABEL_BYTES, MAX_OUTLINE_NODES, MAX_PAGE_BLOCKS, MAX_TEXT_BYTES, OperationRef, OutlineNode,
    Page, TableColumn, Value, ValueKind, hex_of,
};
use prisena_plugin_sdk::document_support::{open_caveats, source_title};

pub(super) const PROPERTY_WINDOW: usize = 16;
pub(super) const RAW_WINDOW: usize = 8192;
const _: () = assert!(2 * RAW_WINDOW <= MAX_CODE_BYTES);
const _: () = assert!(2 * PROPERTY_WINDOW + 3 <= MAX_PAGE_BLOCKS);

fn page_count(items: usize, window: usize) -> usize {
    items.div_ceil(window).max(1)
}

/// Prior component allowance for the closed inline producer. Each property
/// contributes at most two decoded-text copies (table and full-value Code),
/// with a twofold UTF-8-hex expansion. Original bytes have two hex copies (Code
/// and Bytes). Six bounds JSON escaping; four covers a geometric encode Vec
/// beside its source model. Page/row shells and fixed per-page headers include
/// routed subject facts, central metrics/links and the bounded validation collections. This is a conservative requested-storage
/// component, not an allocator/RSS or complete native-C proof.
pub(super) fn open_working_quote(
    root_bytes: usize,
    job_bytes: usize,
    source_bytes: usize,
    occurrences: usize,
    decoded_bytes: usize,
) -> Result<u64, AdapterFailure> {
    let properties = page_count(occurrences, PROPERTY_WINDOW);
    let raw = page_count(source_bytes, RAW_WINDOW);
    let pages = 1usize
        .checked_add(properties)
        .and_then(|n| n.checked_add(raw))
        .ok_or_else(quote_failure)?;
    let text = decoded_bytes
        .checked_mul(4)
        .and_then(|n| n.checked_add(source_bytes.checked_mul(4)?))
        .and_then(|n| n.checked_add(root_bytes.checked_mul(6)?))
        .and_then(|n| n.checked_add(job_bytes.checked_mul(3)?))
        // The landing's eight declared table properties (D24).
        .and_then(|n| n.checked_add(8 * MAX_TEXT_BYTES))
        .and_then(|n| n.checked_add(pages.checked_mul(8192)?))
        .ok_or_else(quote_failure)?;
    let values = occurrences
        .checked_mul(5 * size_of::<Value>() + size_of::<Vec<Value>>())
        .and_then(|n| {
            n.checked_add(pages.checked_mul(size_of::<Page>() + size_of::<OutlineNode>())?)
        })
        .and_then(|n| n.checked_add(occurrences.checked_mul(2 * size_of::<Block>())?))
        .ok_or_else(quote_failure)?;
    let total = text
        .checked_mul(6 * 4)
        .and_then(|n| n.checked_add(values.checked_mul(4)?))
        .and_then(|n| n.checked_add(64 * 1024))
        .ok_or_else(quote_failure)?;
    u64::try_from(total).map_err(|_| quote_failure())
}

fn quote_failure() -> AdapterFailure {
    AdapterFailure::new("hudiBudgetExceeded", "document-quote")
}

/// The table's own mark, drawn only where a surface names the table.
const TARGET: &str = "hudiTable";
/// Captured metadata and evidence: files the Open read.
const FILE: &str = "dataFile";
/// A base file a commit makes a member of the table.
const DATA_FILE: &str = "tableDataFile";
const HISTORY: &str = "tableHistory";
const COMMIT: &str = "tableCommit";
const PARTITION: &str = "partition";
const FILE_GROUP: &str = "fileGroup";
const FILE_SLICE: &str = "fileSlice";

fn page(id: String, title: String, blocks: Vec<Block>) -> Page {
    Page {
        id,
        title: title.clone(),
        kind: Some("Hudi properties".into()),
        icon: Some(FILE.into()),
        breadcrumbs: vec![Breadcrumb::with_icon(title, FILE)],
        tags: Vec::new(),
        actions: Vec::new(),
        blocks,
        load: None,
        detail: None,
    }
}

/// A page draws its concept's mark, on its subject bar and its crumbs.
fn draw(page: &mut Page, icon: &str) {
    page.icon = Some(icon.into());
    for crumb in &mut page.breadcrumbs {
        crumb.icon = Some(icon.into());
    }
}

/// A page that names its own kind.
fn kind(kind: &str, id: String, title: String, blocks: Vec<Block>) -> Page {
    let mut page = page(id, title, blocks);
    page.kind = Some(kind.into());
    page
}

fn facts(title: &str, rows: Vec<KeyValueRow>, provenance: BlockProvenance) -> Block {
    Block::KeyValues {
        title: Some(title.into()),
        rows,
        layout: None,
        tool: None,
        icon: Some("dataFile".into()),
        tone: None,
        provenance: Some(provenance),
    }
}

fn properties_facts(title: &str, rows: Vec<KeyValueRow>) -> Block {
    facts(title, rows, BlockProvenance::DecoderNative).with_tool(BlockTool::Properties)
}

/// A deeper page's figures, which open it (D26, ADR-0177).
fn page_figures(title: &str, icon: &str, rows: Vec<KeyValueRow>) -> Block {
    Block::KeyValues {
        title: Some(title.into()),
        rows,
        layout: Some(KeyValuesLayout::Metrics),
        tool: None,
        icon: Some(icon.into()),
        tone: None,
        provenance: Some(BlockProvenance::DecoderNative),
    }
}

fn metrics(rows: Vec<KeyValueRow>) -> Block {
    Block::KeyValues {
        title: Some("Captured evidence".into()),
        rows,
        layout: Some(KeyValuesLayout::Metrics),
        tool: None,
        icon: Some("dataFile".into()),
        tone: None,
        provenance: Some(BlockProvenance::DecoderNative),
    }
}

fn link(id: String, label: String) -> Value {
    Value::icon_link(label, LinkTarget::Page { page_id: id }, "dataFile")
}

/// The landing page's navigation lists, which the Outline already holds; the
/// final landing pass removes them.
const NAVIGATION: [&str; 6] = [
    "Inspect",
    "Active metadata",
    "Frozen COW recipe",
    "Inspect declared schema",
    "Captured COW catalogs",
    "Captured MOR candidate catalogs",
];

/// Bars the landing picture may draw: a frozen recipe's selected base files
/// or a MOR candidate's file groups, whichever bound is larger.
pub(super) const LANDING_BARS: usize =
    if crate::cow_capture::MAX_SELECTED > crate::cow_capture::mor::MAX_GROUPS {
        crate::cow_capture::MAX_SELECTED
    } else {
        crate::cow_capture::mor::MAX_GROUPS
    };
const _: () = assert!(LANDING_BARS <= prisena_model::document::MAX_KEY_VALUE_ROWS);
/// Text one landing bar holds: its label, its file-ID caption (at most
/// [`FILE_ID_CAPTION`] bytes), its icon and the page its link opens.
const LANDING_BAR_TEXT: usize = 24 + FILE_ID_CAPTION + 16 + 24;
const FILE_ID_CAPTION: usize = 128;
/// Storage the final landing pass adds: four figure rows, their labels,
/// captions, link labels and icons; the source's name as the title; the Rows
/// card of withheld rows (its row, fixed text and reason, a text value); and
/// the picture of its base files (their borrowed names and bytes, one row and
/// its text each, and room for one more block).
pub(super) const LANDING_WORKING_QUOTE: u64 = (4 * 1024
    + MAX_LABEL_BYTES
    + size_of::<KeyValueRow>()
    + 64
    + MAX_TEXT_BYTES
    + LANDING_BARS * (size_of::<KeyValueRow>() + size_of::<(&str, u64)>() + LANDING_BAR_TEXT)
    + 16 * size_of::<Block>()) as u64;

/// The held base files' captured relative paths and observed bytes, for the
/// landing page's picture, within its quote.
pub(super) fn held_parts<'a>(
    held: impl Iterator<Item = &'a crate::cow_capture::PhysicalEvidence>,
) -> Result<Vec<(&'a str, u64)>, AdapterFailure> {
    let mut parts = Vec::new();
    parts
        .try_reserve_exact(LANDING_BARS)
        .map_err(|_| AdapterFailure::new("hudiBudgetExceeded", "document-quote"))?;
    parts.extend(
        held.take(LANDING_BARS)
            .map(|physical| (physical.relative.as_str(), physical.witness.length)),
    );
    Ok(parts)
}

/// What the landing page's figures read once every stage has appended its
/// pages.
pub(super) struct Landing<'a> {
    /// Completed instants of the captured active timeline, when captured.
    pub completed_instants: Option<usize>,
    /// The base files a frozen recipe or MOR candidate holds, their observed
    /// bytes and the page that lists them.
    pub base_files: Option<(usize, u64, &'static str)>,
    /// Each of those base files' captured relative path and observed bytes,
    /// at most [`LANDING_BARS`]: the landing page's picture.
    pub base_parts: Vec<(&'a str, u64)>,
    /// The source's name, the Document's title (D20).
    pub title: &'a str,
    /// Why the page offers no rows, as its Rows card states it (D19).
    pub withheld: Option<&'static str>,
}

/// Rewrites the landing page's head in the page grammar once every stage has
/// appended its pages: the source's name as the title, the table's kind and
/// four captioned figures, linked to the pages that hold their parts; the
/// stage navigation lists the Outline already holds removed; and, when the
/// page offers no rows, the Rows card that says why.
pub(super) fn finish_landing(
    document: &mut InspectionDocumentV1,
    inspection: &PropertiesInspection,
    landing: &Landing<'_>,
) -> Result<(), AdapterFailure> {
    document.title = source_title(landing.title, "Hudi table");
    if let Some(node) = document.outline.first_mut() {
        node.label = "Overview".into();
        node.icon = Some(TARGET.into());
    }
    let Some(overview) = document.pages.first_mut() else {
        return Ok(());
    };
    overview.title = "Overview".into();
    overview.kind = Some("Hudi table".into());
    overview.icon = Some(TARGET.into());
    overview.breadcrumbs = Vec::new();
    overview.blocks.retain(|block| {
        !matches!(block, Block::KeyValues { title: Some(title), .. }
            if NAVIGATION.contains(&title.as_str()))
    });
    for block in &mut overview.blocks {
        if let Block::KeyValues {
            title,
            rows,
            layout: Some(KeyValuesLayout::Metrics),
            icon,
            ..
        } = block
        {
            *title = Some("Table".into());
            *rows = figures(inspection, landing);
            *icon = Some(TARGET.into());
        }
    }
    // Withheld rows state why with the table's other properties, as the
    // other table formats' do (D19).
    if let Some(reason) = landing.withheld {
        overview
            .blocks
            .try_reserve(1)
            .map_err(|_| quote_failure())?;
        overview.blocks.push(Block::KeyValues {
            title: Some("Rows".into()),
            rows: vec![KeyValueRow::new("Preview and Query", Value::absent(reason))],
            layout: None,
            tool: Some(BlockTool::Properties),
            icon: Some(TARGET.into()),
            tone: None,
            provenance: Some(BlockProvenance::DecoderNative),
        });
    }
    nest_outline(document)?;
    let picture = base_file_picture(landing, &document.pages)?;
    let Some(overview) = document.pages.first_mut() else {
        return Ok(());
    };
    // The picture follows the figures (ADR-0177).
    if let Some(picture) = picture {
        let at = overview
            .blocks
            .iter()
            .position(|block| {
                matches!(
                    block,
                    Block::KeyValues {
                        layout: Some(KeyValuesLayout::Metrics),
                        ..
                    }
                )
            })
            .map_or(0, |figures| figures + 1);
        overview
            .blocks
            .try_reserve(1)
            .map_err(|_| quote_failure())?;
        overview.blocks.insert(at, picture);
    }
    Ok(())
}

/// The nesting pass's storage: a new row Vec per level, at most one derived
/// label per row, and the ids and labels of the section rows it adds.
pub(super) const OUTLINE_WORKING_QUOTE: u64 = (MAX_OUTLINE_NODES
    * (2 * size_of::<OutlineNode>() + MAX_LABEL_BYTES + MAX_ID_BYTES + 64)
    + 64 * 1024
    + TRAIL_WORKING_QUOTE) as u64;

/// What one flat Outline row lists: a window of a section, an instant
/// member's window, a window of an evidence catalog, or a row of its own.
#[derive(Clone, Copy, PartialEq)]
enum Family {
    Properties,
    Raw,
    Timeline,
    Member(usize),
    Catalog(&'static str, Evidence),
    Own,
}
#[derive(Clone, Copy, PartialEq)]
enum Evidence {
    Cow,
    Mor,
}
fn family(id: &str) -> Family {
    if let Some(rest) = id.strip_prefix("timeline-raw-") {
        return rest
            .split('-')
            .next()
            .and_then(|member| member.parse().ok())
            .map_or(Family::Own, Family::Member);
    }
    let windowed = |prefix: &str| {
        id.strip_prefix(prefix)
            .and_then(|rest| rest.strip_prefix('-'))
            .is_some_and(|offset| offset.bytes().all(|b| b.is_ascii_digit()) && !offset.is_empty())
    };
    if windowed("properties") {
        Family::Properties
    } else if windowed("raw") {
        Family::Raw
    } else if windowed("timeline") {
        Family::Timeline
    } else if let Some(prefix) = evidence::CATALOG_PREFIXES.into_iter().find(|p| windowed(p)) {
        Family::Catalog(prefix, Evidence::Cow)
    } else if let Some(prefix) = mor_evidence::CATALOG_PREFIXES
        .into_iter()
        .find(|p| windowed(p))
    {
        Family::Catalog(prefix, Evidence::Mor)
    } else {
        Family::Own
    }
}
/// A window's row label under its section: what follows its title's ` · `.
fn window_label(title: &str) -> String {
    let rest = title.split_once(" · ").map_or(title, |(_, rest)| rest);
    if rest.starts_with(|c: char| c.is_ascii_digit()) {
        format!("Entries {rest}")
    } else {
        let mut chars = rest.chars();
        chars.next().map_or_else(String::new, |first| {
            first.to_uppercase().chain(chars).collect()
        })
    }
}
/// One section: its windows under a row that opens the first. A single
/// window stands alone under the section's label.
fn section(
    id: String,
    label: String,
    mut windows: Vec<OutlineNode>,
    mut extra: Vec<OutlineNode>,
) -> Result<Option<OutlineNode>, AdapterFailure> {
    let Some(first) = windows.first() else {
        return Ok(None);
    };
    let page_id = first.page_id.clone();
    let icon = first.icon.clone();
    if windows.len() == 1 && extra.is_empty() {
        let mut only = windows.remove(0);
        only.label = label;
        return Ok(Some(only));
    }
    let mut children = Vec::new();
    children
        .try_reserve_exact(
            windows
                .len()
                .saturating_sub(usize::from(windows.len() == 1))
                + extra.len(),
        )
        .map_err(|_| quote_failure())?;
    if windows.len() > 1 {
        for mut window in windows {
            window.label = window_label(&window.label);
            children.push(window);
        }
    }
    children.append(&mut extra);
    Ok(Some(OutlineNode {
        id,
        label,
        icon,
        page_id,
        children,
        ..Default::default()
    }))
}
/// Nests the flat Outline the stages listed: each window family under one
/// section row, a timeline's instant members under the timeline, and each
/// stage's evidence catalogs under one row. Other rows stay as they are, in
/// the order they were listed.
fn nest_outline(document: &mut InspectionDocumentV1) -> Result<(), AdapterFailure> {
    let flat = std::mem::take(&mut document.outline);
    let mut order: Vec<Family> = Vec::new();
    let mut groups: Vec<Vec<OutlineNode>> = Vec::new();
    order
        .try_reserve_exact(flat.len())
        .map_err(|_| quote_failure())?;
    groups
        .try_reserve_exact(flat.len())
        .map_err(|_| quote_failure())?;
    for node in flat {
        let kind = family(&node.id);
        let slot = match order
            .iter()
            .position(|seen| *seen == kind && kind != Family::Own)
        {
            Some(slot) => slot,
            None => {
                order.push(kind);
                groups.push(Vec::new());
                order.len() - 1
            }
        };
        groups[slot].try_reserve(1).map_err(|_| quote_failure())?;
        groups[slot].push(node);
    }
    // Instant members join the timeline; catalogs join their evidence row.
    let mut members = Vec::new();
    members
        .try_reserve_exact(order.len())
        .map_err(|_| quote_failure())?;
    let mut catalogs: [Vec<OutlineNode>; 2] = [Vec::new(), Vec::new()];
    let mut rows = Vec::new();
    rows.try_reserve_exact(order.len())
        .map_err(|_| quote_failure())?;
    let mut placed: Vec<(usize, Family)> = Vec::new();
    placed
        .try_reserve_exact(order.len())
        .map_err(|_| quote_failure())?;
    for (kind, nodes) in order.iter().copied().zip(groups) {
        match kind {
            Family::Member(member) => {
                if let Some(row) = section(
                    format!("timeline-member-{member}"),
                    format!("Active member #{member}"),
                    nodes,
                    Vec::new(),
                )? {
                    members.push(row);
                }
            }
            Family::Catalog(prefix, evidence) => {
                let label = nodes
                    .first()
                    .and_then(|node| node.label.split_once(" · "))
                    .map_or_else(|| prefix.to_owned(), |(title, _)| title.to_owned());
                if let Some(row) = section(format!("{prefix}-section"), label, nodes, Vec::new())? {
                    let bucket = &mut catalogs[evidence as usize];
                    bucket.try_reserve(1).map_err(|_| quote_failure())?;
                    bucket.push(row);
                }
                let marker = Family::Catalog("", evidence);
                if !placed.iter().any(|(_, seen)| *seen == marker) {
                    placed.push((rows.len(), marker));
                    rows.push(OutlineNode::default());
                }
            }
            Family::Timeline => {
                placed.push((rows.len(), Family::Timeline));
                rows.push(OutlineNode::default());
                // The windows wait for the members listed after them.
                members.push(OutlineNode {
                    id: String::new(),
                    children: nodes,
                    ..Default::default()
                });
            }
            Family::Properties | Family::Raw => {
                let (id, label) = if kind == Family::Properties {
                    ("properties", "Properties")
                } else {
                    ("raw", "Captured properties")
                };
                if let Some(row) = section(id.into(), label.into(), nodes, Vec::new())? {
                    rows.push(row);
                }
            }
            Family::Own => rows.extend(nodes),
        }
    }
    for (at, kind) in placed {
        rows[at] = match kind {
            Family::Timeline => {
                let windows_at = members
                    .iter()
                    .position(|node| node.id.is_empty())
                    .ok_or_else(quote_failure)?;
                let windows = members.remove(windows_at).children;
                let instant_members = std::mem::take(&mut members);
                section(
                    "timeline".into(),
                    "Active timeline".into(),
                    windows,
                    instant_members,
                )?
                .ok_or_else(quote_failure)?
            }
            Family::Catalog(_, evidence) => {
                let children = std::mem::take(&mut catalogs[evidence as usize]);
                OutlineNode {
                    id: match evidence {
                        Evidence::Cow => "cow-evidence".into(),
                        Evidence::Mor => "mor-evidence".into(),
                    },
                    label: match evidence {
                        Evidence::Cow => "Captured COW evidence".into(),
                        Evidence::Mor => "Captured MOR evidence".into(),
                    },
                    icon: Some(FILE.into()),
                    count: Some(children.len() as u64),
                    children,
                    ..Default::default()
                }
            }
            _ => return Err(quote_failure()),
        };
    }
    // Members without a listed timeline window still stay reachable.
    rows.append(&mut members);
    document.outline = rows;
    trail_pages(document)
}

/// Crumbs a trail holds at most: the partition tree's grouping row, its
/// partition, file group and slice, and the page itself.
const MAX_TRAIL: usize = 5;
/// The trails' storage: for every page, at most [`MAX_TRAIL`] crumbs with
/// their labels and icons, and the walk's own path.
pub(super) const TRAIL_WORKING_QUOTE: usize = prisena_model::document::MAX_DOCUMENT_PAGES
    * MAX_TRAIL
    * (size_of::<Breadcrumb>() + MAX_LABEL_BYTES + 32)
    + MAX_TRAIL * size_of::<(&str, Option<&str>)>();

/// Gives every page the Outline lists a trail of the rows above it and its
/// own title (D22), so its crumbs read the Outline that nests it. The
/// landing page keeps none; a page two rows open takes its deepest trail.
fn trail_pages(document: &mut InspectionDocumentV1) -> Result<(), AdapterFailure> {
    fn walk<'o>(
        nodes: &'o [OutlineNode],
        path: &mut Vec<(&'o str, Option<&'o str>)>,
        pages: &mut [Page],
    ) -> Result<(), AdapterFailure> {
        for node in nodes {
            if let Some(index) = node
                .page_id
                .as_deref()
                .and_then(|id| pages.iter().position(|page| page.id == id))
                .filter(|&index| index > 0)
            {
                let page = &mut pages[index];
                let mut trail = Vec::new();
                trail
                    .try_reserve_exact(path.len() + 1)
                    .map_err(|_| quote_failure())?;
                for (label, icon) in path.iter() {
                    trail.push(Breadcrumb {
                        label: (*label).to_owned(),
                        icon: icon.map(str::to_owned),
                    });
                }
                trail.push(Breadcrumb {
                    label: page.title.clone(),
                    icon: page.icon.clone(),
                });
                page.breadcrumbs = trail;
            }
            if !node.children.is_empty() {
                if path.len() + 1 >= MAX_TRAIL {
                    return Err(quote_failure());
                }
                path.push((node.label.as_str(), node.icon.as_deref()));
                walk(&node.children, path, pages)?;
                path.pop();
            }
        }
        Ok(())
    }
    let outline = std::mem::take(&mut document.outline);
    let mut path = Vec::new();
    path.try_reserve_exact(MAX_TRAIL)
        .map_err(|_| quote_failure())?;
    let walked = walk(&outline, &mut path, &mut document.pages);
    document.outline = outline;
    walked
}

/// The landing page's picture: each held base file's observed bytes,
/// labelled `Group #n` and captioned with the file ID its name
/// declares, opening the page that lists them. A few are bars; more are a
/// series.
/// The page a landing bar opens: its file group's own page, else the Groups
/// window that lists it, else the page listing every base file (D21).
fn bar_target(pages: &[Page], listing: &'static str, group: usize) -> LinkTarget {
    if listing == "cow-recipe" {
        for id in evidence::group_pages(group) {
            if pages.iter().any(|page| page.id == id) {
                return LinkTarget::page(id);
            }
        }
    }
    LinkTarget::page(listing)
}

fn base_file_picture(
    landing: &Landing<'_>,
    pages: &[Page],
) -> Result<Option<Block>, AdapterFailure> {
    let Some((_, _, listing)) = landing.base_files else {
        return Ok(None);
    };
    if landing.base_parts.is_empty() {
        return Ok(None);
    }
    let mut rows = Vec::new();
    rows.try_reserve_exact(landing.base_parts.len())
        .map_err(|_| quote_failure())?;
    for (group, (path, bytes)) in landing.base_parts.iter().take(LANDING_BARS).enumerate() {
        let row = KeyValueRow::new(format!("Group #{group}"), cow::observed_bytes(*bytes))
            .with_icon(DATA_FILE)
            .with_link(bar_target(pages, listing, group));
        // A base file is named `<file ID>_<write token>_<instant>.<extension>`.
        let name = path.rsplit('/').next().unwrap_or(path);
        let file_id = name.split('_').next().unwrap_or(name);
        rows.push(if file_id.len() <= FILE_ID_CAPTION {
            row.with_detail(file_id)
        } else {
            row
        });
    }
    let layout = if rows.len() <= 16 {
        KeyValuesLayout::Bars
    } else {
        KeyValuesLayout::Series
    };
    Ok(Some(Block::KeyValues {
        title: Some("Base-file bytes per file group".into()),
        rows,
        layout: Some(layout),
        tool: None,
        icon: Some(DATA_FILE.into()),
        tone: None,
        provenance: None,
    }))
}

fn figures(inspection: &PropertiesInspection, landing: &Landing<'_>) -> Vec<KeyValueRow> {
    let unheld = "No frozen recipe or MOR candidate was captured";
    // The declared table version as a number; its type and layout, as
    // declared, are its caption, which a long type name fits.
    let version = inspection
        .get("hoodie.table.version")
        .and_then(|text| text.parse::<u64>().ok())
        .filter(|version| *version <= prisena_model::document::MAX_EXACT_INTEGER)
        .map_or_else(
            || declared(inspection, "hoodie.table.version"),
            Value::count,
        );
    let declared_or = |key: &str| {
        inspection
            .get(key)
            .filter(|text| text.len() <= 64 && representable(text))
            .unwrap_or("not declared")
    };
    vec![
        KeyValueRow::new("Table version", version)
            .with_icon(TARGET)
            .with_detail(format!(
                "{} · layout {}",
                declared_or("hoodie.table.type"),
                declared_or("hoodie.timeline.layout.version")
            )),
        KeyValueRow::new(
            "Completed instants",
            landing.completed_instants.map_or_else(
                || Value::absent("The active timeline was not captured"),
                |n| Value::link(n.to_string(), LinkTarget::page("timeline-0")),
            ),
        )
        .with_icon(COMMIT)
        .with_detail("In the active timeline"),
        KeyValueRow::new(
            "Base files",
            landing.base_files.map_or_else(
                || Value::absent(unheld),
                |(n, _, page)| Value::link(n.to_string(), LinkTarget::page(page)),
            ),
        )
        .with_icon(DATA_FILE)
        .with_detail("Held for the snapshot"),
        KeyValueRow::new(
            "Base-file bytes",
            landing.base_files.map_or_else(
                || Value::absent(unheld),
                |(_, bytes, _)| cow::observed_bytes(bytes),
            ),
        )
        .with_icon(DATA_FILE)
        .with_detail("Observed at capture"),
    ]
}

/// The Evidence scope caption once a frozen recipe offers its snapshot rows.
const ROWS_ON_REQUEST: &str = "Snapshot rows read on Preview or Query";

fn preview_operation() -> OperationRef {
    OperationRef::new("hudi.preview")
}

/// The data action a page offers from its subject bar: the snapshot's rows,
/// read into the Preview Tool.
fn preview_action() -> Value {
    Value::icon_link(
        "Preview data",
        LinkTarget::rows(preview_operation()),
        "preview",
    )
}

/// Names the columns the landing page's snapshot rows carry, once Open has
/// stated them (D23). Only the landing page reads the whole snapshot; a
/// slice's rows, like a Parquet Row Group's, state none.
pub(super) fn hint_snapshot_rows(
    document: &mut InspectionDocumentV1,
    hint: Option<Vec<TableColumn>>,
) {
    let Some(hint) = hint else {
        return;
    };
    let rows = document.pages.first_mut().and_then(|landing| {
        landing.blocks.iter_mut().find(|block| {
            matches!(block, Block::Rows { operation, .. } if operation.function_id == "hudi.preview")
        })
    });
    if let Some(Block::Rows { columns_hint, .. }) = rows {
        *columns_hint = Some(hint);
    }
}

/// The landing page's snapshot rows, read by the Preview Tool.
fn snapshot_rows() -> Block {
    Block::Rows {
        title: Some("Snapshot rows".into()),
        operation: preview_operation(),
        columns_hint: None,
        tool: None,
        icon: Some("preview".into()),
        tone: None,
        provenance: None,
    }
}

/// The landing page's Evidence scope figure, and the rows it reads when the
/// captured recipe offers them.
fn set_evidence_scope(row: &mut KeyValueRow, scope: &str, offers_rows: bool) {
    row.value = Value::text(scope);
    if offers_rows {
        row.detail = Some(ROWS_ON_REQUEST.into());
    }
}

fn representable(text: &str) -> bool {
    text.chars()
        .all(|character| !character.is_control() || matches!(character, '\t' | '\r' | '\n'))
}

/// Whether a table cell shows `text` as it is.
fn shown(text: &str) -> bool {
    text.len() <= MAX_TEXT_BYTES && representable(text)
}

fn cell(text: &str) -> Value {
    if shown(text) {
        Value::text(text)
    } else {
        Value::absent("complete decoded evidence is below this table")
    }
}

/// A captured window as text: its bytes decoded as UTF-8, less a character
/// either edge of the window cuts. None when another byte is not UTF-8 or the
/// text holds a control character other than a tab or line break, when the
/// window's one reading is its bytes (D25).
fn window_text(window: &[u8]) -> Option<&str> {
    let lead = window
        .iter()
        .take(3)
        .take_while(|byte| **byte & 0xC0 == 0x80)
        .count();
    let body = &window[lead..];
    let text = match std::str::from_utf8(body) {
        Ok(text) => text,
        Err(error) if error.error_len().is_none() => {
            std::str::from_utf8(&body[..error.valid_up_to()]).ok()?
        }
        Err(_) => return None,
    };
    (!text.is_empty() && representable(text)).then_some(text)
}

fn declared(inspection: &PropertiesInspection, key: &str) -> Value {
    inspection.get(key).map_or_else(
        || Value::absent("not declared in captured properties"),
        |text| {
            if text.len() <= MAX_TEXT_BYTES && representable(text) {
                Value::text(text)
            } else {
                Value::absent("complete declaration is on its Properties page")
            }
        },
    )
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

/// A window page's previous and next windows, which its subject bar offers
/// (D25), as Parquet's listings page.
fn paging(prefix: &str, offset: usize, total: usize, window: usize) -> Vec<Value> {
    let mut actions = Vec::with_capacity(2);
    if offset > 0 {
        let previous = offset.saturating_sub(window);
        actions.push(Value::link(
            "Previous window",
            LinkTarget::page(format!("{prefix}-{previous}")),
        ));
    }
    if let Some(next) = offset.checked_add(window).filter(|next| *next < total) {
        actions.push(Value::link(
            "Next window",
            LinkTarget::page(format!("{prefix}-{next}")),
        ));
    }
    actions
}

fn full_decoded(kind: &str, ordinal: usize, value: &str) -> Block {
    let (title, text) = if representable(value) {
        (
            format!("Complete decoded {kind} · occurrence {ordinal}"),
            value.to_owned(),
        )
    } else {
        (
            format!("Decoded {kind} UTF-8 bytes (hex) · occurrence {ordinal}"),
            hex_of(value.as_bytes()),
        )
    };
    Block::Code {
        title: Some(title),
        language: "text".into(),
        text,
        tool: None,
        icon: Some("dataFile".into()),
        tone: None,
        provenance: Some(BlockProvenance::DecoderNative),
    }
}

fn properties(inspection: &PropertiesInspection, offset: usize) -> Page {
    let all = inspection.occurrences();
    let end = offset.saturating_add(PROPERTY_WINDOW).min(all.len());
    let selected = &all[offset..end];
    let mut blocks = Vec::with_capacity(2 * selected.len() + 3);
    let stats = inspection.stats();
    blocks.push(page_figures(
        "Properties",
        FILE,
        vec![
            KeyValueRow::new("Property occurrences", Value::count(all.len() as u64))
                .with_icon(FILE)
                .with_detail("In source order, duplicates included"),
            KeyValueRow::new("Decoded bytes", Value::bytes(stats.decoded_bytes as u64))
                .with_icon(FILE)
                .with_detail("Of the decoded properties"),
        ],
    ));
    blocks.push(properties_facts(
        "Property window",
        vec![
            KeyValueRow::new("Captured member", Value::text(super::PROPERTIES_MEMBER)),
            KeyValueRow::new("First occurrence", Value::count(offset as u64)),
            KeyValueRow::new("End occurrence", Value::count(end as u64)),
            KeyValueRow::new("Total property occurrences", Value::count(all.len() as u64)),
        ],
    ));
    let rows = selected
        .iter()
        .enumerate()
        .map(|(local, occurrence)| {
            let ordinal = offset + local;
            let range = occurrence.source_range();
            let effective = !all[ordinal + 1..]
                .iter()
                .any(|later| later.key() == occurrence.key());
            vec![
                cell(occurrence.key()),
                cell(occurrence.value()),
                Value::count(range.start as u64),
                Value::count(range.end as u64),
                Value::text(if effective {
                    "Last occurrence"
                } else {
                    "Overwritten"
                }),
            ]
        })
        .collect();
    blocks.push(Block::Table {
        title: Some("Decoded property occurrences".into()),
        columns: vec![
            column("key", "Decoded key", ValueKind::Text),
            column("value", "Decoded value", ValueKind::Text),
            column("start", "Source start byte", ValueKind::Number),
            column("end", "Source end byte", ValueKind::Number),
            column("lookup", "Lookup precedence", ValueKind::Text),
        ],
        rows,
        offset: Some(offset as u64),
        total: Some(all.len() as u64),
        more: None,
        previous: None,
        tool: None,
        icon: Some("dataFile".into()),
        tone: None,
        provenance: Some(BlockProvenance::DecoderNative),
    });
    for (local, occurrence) in selected.iter().enumerate() {
        let ordinal = offset + local;
        for (kind, value) in [("key", occurrence.key()), ("value", occurrence.value())] {
            if value.len() > MAX_TEXT_BYTES || !representable(value) {
                blocks.push(full_decoded(kind, ordinal, value));
            }
        }
    }
    let mut page = kind(
        "Properties",
        format!("properties-{offset}"),
        format!("Properties · occurrences {offset}–{end}"),
        blocks,
    );
    page.actions = paging("properties", offset, all.len(), PROPERTY_WINDOW);
    page
}

fn raw(bytes: &[u8], offset: usize) -> Page {
    let end = offset.saturating_add(RAW_WINDOW).min(bytes.len());
    let window = &bytes[offset..end];
    let mut blocks = Vec::with_capacity(4);
    blocks.push(page_figures(
        "Captured properties",
        FILE,
        vec![
            KeyValueRow::new("Captured bytes", Value::bytes(bytes.len() as u64))
                .with_icon(FILE)
                .with_detail("Of the properties member"),
            KeyValueRow::new("Window bytes", Value::bytes((end - offset) as u64))
                .with_icon(FILE)
                .with_detail("Shown on this page"),
        ],
    ));
    blocks.push(properties_facts(
        "Captured source window",
        vec![
            KeyValueRow::new("Captured member", Value::text(super::PROPERTIES_MEMBER)),
            KeyValueRow::new("First source byte", Value::count(offset as u64)),
            KeyValueRow::new("End source byte", Value::count(end as u64)),
            KeyValueRow::new(
                "Total captured source bytes",
                Value::bytes(bytes.len() as u64),
            ),
        ],
    ));
    // The window's bytes, and its text when they decode as such: each reading
    // once (D25).
    blocks.push(Block::Bytes {
        title: Some("Captured source window".into()),
        views: vec![ByteView {
            label: "Captured source window".into(),
            offset_label: "Window byte".into(),
            length: window.len() as u64,
            file_offset: Some(offset as u64),
            ranges: Vec::new(),
            fields: Vec::new(),
            first_window: Some(hex_of(window)),
            read: None,
            unavailable: None,
        }],
        tool: None,
        icon: Some("dataFile".into()),
        tone: None,
        provenance: Some(BlockProvenance::SourceArtifact),
    });
    if let Some(text) = window_text(window) {
        blocks.push(Block::Code {
            title: Some("Original properties text decoded as UTF-8".into()),
            language: "text".into(),
            text: text.to_owned(),
            tool: None,
            icon: Some("dataFile".into()),
            tone: None,
            provenance: Some(BlockProvenance::SourceArtifact),
        });
    }
    let mut page = kind(
        "Captured properties",
        format!("raw-{offset}"),
        format!("Captured properties · bytes {offset}–{end}"),
        blocks,
    );
    page.actions = paging("raw", offset, bytes.len(), RAW_WINDOW);
    page
}

pub(super) fn open(
    inspection: &PropertiesInspection,
    bytes: &[u8],
    overview: &DocumentOverviewV1,
) -> InspectionDocumentV1 {
    let stats = inspection.stats();
    let properties_count = page_count(stats.occurrences, PROPERTY_WINDOW);
    let raw_count = page_count(bytes.len(), RAW_WINDOW);
    let mut pages = Vec::with_capacity(1 + properties_count + raw_count);
    pages.push(page(
        "overview".into(),
        "Captured Hudi properties".into(),
        vec![
            metrics(vec![
                KeyValueRow::new(
                    "Captured source bytes",
                    Value::bytes(stats.input_bytes as u64),
                )
                .with_detail("Original captured properties member"),
                KeyValueRow::new(
                    "Property occurrences",
                    Value::count(stats.occurrences as u64),
                )
                .with_detail("Source order, including duplicate keys"),
                KeyValueRow::new("Evidence scope", Value::text("Properties only"))
                    .with_detail("No Snapshot or table rows admitted"),
            ]),
            properties_facts(
                "Captured properties",
                vec![
                    KeyValueRow::new("Captured member", Value::text(super::PROPERTIES_MEMBER)),
                    KeyValueRow::new(
                        "Decoded UTF-8 bytes",
                        Value::bytes(stats.decoded_bytes as u64),
                    ),
                    KeyValueRow::new(
                        "Declared table name",
                        declared(inspection, "hoodie.table.name"),
                    ),
                    KeyValueRow::new(
                        "Declared table type",
                        declared(inspection, "hoodie.table.type"),
                    ),
                    KeyValueRow::new(
                        "Declared table version",
                        declared(inspection, "hoodie.table.version"),
                    ),
                    KeyValueRow::new(
                        "Declared timeline layout",
                        declared(inspection, "hoodie.timeline.layout.version"),
                    ),
                    // What keys, orders and stores the table's records (D24).
                    KeyValueRow::new(
                        "Declared record key fields",
                        declared(inspection, "hoodie.table.recordkey.fields"),
                    ),
                    KeyValueRow::new(
                        "Declared partition fields",
                        declared(inspection, "hoodie.table.partition.fields"),
                    ),
                    KeyValueRow::new(
                        "Declared precombine field",
                        declared(inspection, "hoodie.table.precombine.field"),
                    ),
                    KeyValueRow::new(
                        "Declared base file format",
                        declared(inspection, "hoodie.table.base.file.format"),
                    ),
                    KeyValueRow::new(
                        "Checksum",
                        Value::absent("not verified; any checksum is a declaration only"),
                    ),
                    KeyValueRow::new(
                        "Snapshot",
                        Value::absent("timeline and file slices have not been captured"),
                    ),
                    KeyValueRow::new("Revision", Value::revision(&overview.source_revision))
                        .trace(),
                ],
            ),
            facts(
                "Inspect",
                vec![
                    KeyValueRow::new(
                        "Decoded properties",
                        link("properties-0".into(), "Properties".into()),
                    ),
                    KeyValueRow::new(
                        "Original source",
                        link("raw-0".into(), "Captured properties bytes".into()),
                    ),
                ],
                BlockProvenance::DecoderNative,
            ),
        ]
        .into_iter()
        // What the Open could not settle is the table's, so the Properties
        // Tool states it with the table's other properties (D19).
        .chain(open_caveats(&overview.warnings))
        .collect(),
    ));
    for index in 0..properties_count {
        pages.push(properties(inspection, index * PROPERTY_WINDOW));
    }
    for index in 0..raw_count {
        pages.push(raw(bytes, index * RAW_WINDOW));
    }
    let outline = pages
        .iter()
        .map(|page| OutlineNode {
            id: page.id.clone(),
            label: page.title.clone(),
            page_id: Some(page.id.clone()),
            // Each row draws the mark its page draws.
            icon: page.icon.clone(),
            ..Default::default()
        })
        .collect();
    InspectionDocumentV1::new("Hudi properties", outline, pages)
}

#[path = "document_timeline.rs"]
mod timeline;
pub(super) use timeline::{append as append_timeline, working_quote as timeline_working_quote};

#[path = "document_cow.rs"]
mod cow;
pub(super) use cow::{append as append_cow, working_quote as cow_working_quote};

/// Open candidate evidence plus a separate bounded row operation. The already
/// reserved disjoint COW document upper includes eight Block shells and bounded
/// copy, exceeding these replacements plus one fixed Rows shell and its Preview
/// data action. No additional
/// page, source read, row count, physical/schema value or Snapshot is invented.
pub(super) fn append_mor(
    document: &mut InspectionDocumentV1,
    has_base_origins: bool,
    mut check: impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<(), AdapterFailure> {
    check()?;
    if let Some(overview) = document.pages.first_mut() {
        for block in &mut overview.blocks {
            if let Block::KeyValues { rows, .. } = block {
                for row in rows {
                    check()?;
                    if row.label == "Evidence scope" {
                        set_evidence_scope(
                            row,
                            "Frozen MOR candidate members only",
                            has_base_origins,
                        );
                    }
                    if row.label == "Snapshot" {
                        row.value = Value::absent(
                            "Open retains base/log members and observed witnesses; Preview and Query separately validate framing, schemas, all admitted records and the complete merge",
                        );
                    }
                }
            }
        }
        if has_base_origins {
            overview.blocks.push(snapshot_rows());
            overview.actions = vec![preview_action()];
        }
    }
    check()
}

#[path = "document_schema.rs"]
mod schema;
pub(super) use schema::{
    append as append_schema, names_working_quote as schema_names_working_quote,
    top_level_fields as schema_top_level_fields, working_quote as schema_working_quote,
};

#[path = "document_encoding.rs"]
mod encoding;
pub(super) use encoding::{
    encode_open as encode_open_bounded, working_quote as encoding_working_quote,
};

#[path = "document_evidence.rs"]
mod evidence;
pub(super) use evidence::{
    CATALOG_WINDOW as COW_CATALOG_WINDOW, append as append_cow_evidence,
    working_quote as cow_evidence_working_quote,
};

#[path = "document_slice.rs"]
mod slice;
pub(crate) use slice::{
    SliceRequest, SliceWindow, window as slice_window, window_bytes as slice_window_bytes,
};

#[path = "document_mor_evidence.rs"]
mod mor_evidence;
pub(super) use mor_evidence::{
    ASSOCIATION_WINDOW as MOR_ASSOCIATION_WINDOW, append as append_mor_evidence,
    working_quote as mor_evidence_working_quote,
};

#[cfg(test)]
#[path = "document_landing_tests.rs"]
mod landing_tests;
