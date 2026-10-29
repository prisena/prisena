//! Inline projection over the one captured active namespace and its raw bytes.
//! This contains no source read, transition reduction or snapshot selection.
use super::*;
use crate::timeline_capture::{self, ActiveTimeline, Scope};
use prisena_format_worker_runtime::{AdapterFailure, LocalSourceEntryKind};
use prisena_hudi::timeline::{
    CompletionDeclaration, InstantAction, InstantState, TimelineNameDeclaration,
};
use prisena_model::document::{ByteSegment, ByteTone, ByteView, MAX_BYTE_SEGMENTS};
use prisena_plugin_sdk::local_table::TableMemberId;
use std::ops::Range;

const WINDOW: usize = 16;
const COLUMNS: usize = 8;
const MAX_HEADER_TEXT_VALUES: usize = 12;
/// The bars of the timeline's picture: each instant action Hudi names, in its
/// own order, and one for every action it does not.
const ACTIONS: [&str; 13] = [
    "commit",
    "deltacommit",
    "replacecommit",
    "clean",
    "compaction",
    "logcompaction",
    "clustering",
    "rollback",
    "restore",
    "savepoint",
    "indexing",
    "schemacommit",
    "Other actions",
];
/// The picture's storage: one row per bar, two caption parts and their text,
/// and room for its block on the first page.
const ACTION_PICTURE: usize = ACTIONS.len()
    * (size_of::<KeyValueRow>() + 2 * size_of::<DetailPart>() + 64)
    + 2 * size_of::<Block>();

/// Conservative closed-producer component: at most eight bounded Text values
/// per listing row and twelve large-value envelopes per page header, plus
/// exact original raw-byte and basename hex families. Six bounds JSON escaping;
/// four covers model capacities and encoding old/new Vec overlap. Validation
/// keys, page/column/row shells and each basename Code have separate terms.
pub(crate) fn working_quote(entries: usize, bytes: usize) -> Result<u64, AdapterFailure> {
    let pages = entries
        .div_ceil(WINDOW)
        .max(1)
        .checked_add(entries)
        .and_then(|n| n.checked_add(bytes.div_ceil(RAW_WINDOW)))
        .ok_or_else(quote_failure)?;
    let rows = entries.checked_mul(COLUMNS).ok_or_else(quote_failure)?;
    let text = pages
        .checked_mul(MAX_HEADER_TEXT_VALUES)
        .and_then(|n| n.checked_add(rows))
        .and_then(|n| n.checked_mul(MAX_TEXT_BYTES))
        .and_then(|n| n.checked_add(bytes.checked_mul(4)?))
        .and_then(|n| n.checked_add(entries.checked_mul(2 * timeline_capture::MAX_NAME_BYTES)?))
        .ok_or_else(quote_failure)?;
    let shells = pages
        .checked_mul(
            size_of::<Page>()
                + size_of::<OutlineNode>()
                + 4 * size_of::<Block>()
                + 12 * size_of::<KeyValueRow>()
                + COLUMNS * size_of::<TableColumn>(),
        )
        .and_then(|n| n.checked_add(rows.checked_mul(size_of::<Value>())?))
        .and_then(|n| {
            n.checked_add(entries.checked_mul(size_of::<Vec<Value>>() + size_of::<Block>())?)
        })
        .ok_or_else(quote_failure)?;
    let total = text
        .checked_mul(6 * 4)
        .and_then(|n| n.checked_add(shells.checked_mul(4)?))
        .and_then(|n| n.checked_add(pages.checked_mul(size_of::<String>() * 4 + 1024)?))
        .and_then(|n| n.checked_add(ACTION_PICTURE.checked_mul(6 * 4)?))
        .ok_or_else(quote_failure)?;
    u64::try_from(total).map_err(|_| quote_failure())
}

/// The first timeline page's picture (ADR-0177): the instants each action
/// names, captioned with how many are completed. No instant, no picture.
fn action_picture<'a>(
    declarations: impl Iterator<Item = TimelineNameDeclaration<'a>>,
) -> Result<Option<Block>, AdapterFailure> {
    let mut counts = [(0u64, 0u64); ACTIONS.len()];
    for declaration in declarations {
        let TimelineNameDeclaration::Instant(instant) = declaration else {
            continue;
        };
        let bar = match instant.action() {
            InstantAction::Unknown(_) => ACTIONS.len() - 1,
            known => ACTIONS
                .iter()
                .position(|action| *action == known.as_str())
                .unwrap_or(ACTIONS.len() - 1),
        };
        counts[bar].0 += 1;
        if instant.state() == InstantState::Completed {
            counts[bar].1 += 1;
        }
    }
    let bars = counts.iter().filter(|(instants, _)| *instants > 0).count();
    if bars == 0 {
        return Ok(None);
    }
    let mut rows = Vec::new();
    rows.try_reserve_exact(bars).map_err(|_| quote_failure())?;
    for (action, (instants, completed)) in ACTIONS.iter().zip(counts) {
        if instants > 0 {
            rows.push(
                KeyValueRow::new(*action, Value::count(instants))
                    .with_icon(COMMIT)
                    .with_detail_parts(vec![
                        DetailPart::number(completed as f64),
                        DetailPart::text(" completed"),
                    ]),
            );
        }
    }
    Ok(Some(Block::KeyValues {
        title: Some("Instants per action".into()),
        rows,
        layout: Some(KeyValuesLayout::Bars),
        tool: None,
        icon: Some(COMMIT.into()),
        tone: None,
        provenance: None,
    }))
}

fn completion(value: CompletionDeclaration<'_>) -> Value {
    match value {
        CompletionDeclaration::Explicit(value) => Value::text(value.as_str()),
        CompletionDeclaration::Pending => {
            Value::absent("pending filename; no completion declaration")
        }
        CompletionDeclaration::LayoutOneNotInName => {
            Value::absent("not encoded in layout-one filename")
        }
        CompletionDeclaration::LegacyLayoutTwoModificationTimeRequired => {
            Value::absent("legacy filename; mtime interpretation has not been admitted")
        }
    }
}

fn metadata_page(id: String, title: String, blocks: Vec<Block>) -> Page {
    let mut result = page(id, title, blocks);
    // An instant's captured member, or a window of the active namespace.
    let (kind, icon) = if result.id.starts_with("timeline-raw-") {
        ("Instant member", COMMIT)
    } else {
        ("Active timeline", HISTORY)
    };
    result.kind = Some(kind.into());
    draw(&mut result, icon);
    result
}

fn payload_id(ordinal: usize, offset: usize) -> String {
    format!("timeline-raw-{ordinal}-{offset}")
}

/// Whether a captured member is JSON text, as a completed commit's metadata
/// is: UTF-8 with no control character but tabs and line breaks, opening an
/// object or an array. Only such a member's windows read as JSON (D25).
fn member_json(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes)
        .is_ok_and(|text| representable(text) && text.trim_start().starts_with(['{', '[']))
}

fn payload_page(
    timeline: &ActiveTimeline,
    entry: &timeline_capture::Entry,
    bytes: &[u8],
    offset: usize,
    json: bool,
) -> Page {
    let end = offset.saturating_add(RAW_WINDOW).min(bytes.len());
    let window = &bytes[offset..end];
    let reference = format!("{}/{}", timeline.directory, entry.name);
    let mut blocks = vec![
        page_figures(
            "Instant member",
            COMMIT,
            vec![
                KeyValueRow::new("Member bytes", Value::bytes(bytes.len() as u64))
                    .with_icon(COMMIT)
                    .with_detail("Captured at Open"),
                KeyValueRow::new("Window bytes", Value::bytes((end - offset) as u64))
                    .with_icon(COMMIT)
                    .with_detail("Shown on this page"),
            ],
        ),
        properties_facts(
            "Captured instant member",
            vec![
                KeyValueRow::new("Captured member", cell(&reference)),
                KeyValueRow::new("Native listing ordinal", Value::count(entry.ordinal as u64)),
                KeyValueRow::new("First source byte", Value::count(offset as u64)),
                KeyValueRow::new("End source byte", Value::count(end as u64)),
                KeyValueRow::new(
                    "Total captured member bytes",
                    Value::bytes(bytes.len() as u64),
                ),
            ],
        ),
    ];
    // The window's bytes, and a JSON member's text: each reading once (D25).
    blocks.push(Block::Bytes {
        title: Some("Captured instant payload".into()),
        views: vec![ByteView {
            label: "Captured instant payload".into(),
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
    if json && let Some(text) = window_text(window) {
        blocks.push(Block::Code {
            title: Some("Original JSON bytes decoded as UTF-8".into()),
            language: "json".into(),
            text: text.to_owned(),
            tool: None,
            icon: Some("dataFile".into()),
            tone: None,
            provenance: Some(BlockProvenance::SourceArtifact),
        });
    }
    let mut page = metadata_page(
        payload_id(entry.ordinal, offset),
        format!("Active member #{} · bytes {offset}–{end}", entry.ordinal),
        blocks,
    );
    page.actions = paging(
        &format!("timeline-raw-{}", entry.ordinal),
        offset,
        bytes.len(),
        RAW_WINDOW,
    );
    page
}

/// A token an evidence page reads from a captured instant payload: the
/// payload's listing ordinal, its byte range, and what the page reads it as.
pub(crate) struct PayloadToken {
    pub(crate) ordinal: usize,
    pub(crate) range: Range<usize>,
    pub(crate) label: String,
}

/// What [`mark_payload_tokens`] requests for `tokens` disjoint tokens, each
/// labelled in at most `label` bytes: the tokens, a staged mark with its
/// label in each window a token lies in, at most one per token and one per
/// captured payload window, then each marked window's merged ranges, the
/// [`MAX_BYTE_SEGMENTS`] it kept beside the new ones, and one page id at a
/// time.
pub(crate) fn payload_marks_quote(tokens: usize, label: usize) -> Option<usize> {
    let windows = timeline_capture::MAX_PAYLOAD_TOTAL
        .div_ceil(RAW_WINDOW)
        .checked_add(timeline_capture::MAX_ENTRIES)?;
    let marks = tokens.checked_add(windows)?;
    tokens
        .checked_mul(size_of::<PayloadToken>() + label)?
        .checked_add(
            marks.checked_mul(
                size_of::<(usize, ByteSegment)>() + size_of::<ByteSegment>() + label,
            )?,
        )?
        .checked_add(windows.checked_mul(MAX_BYTE_SEGMENTS * size_of::<ByteSegment>())?)?
        .checked_add(MAX_ID_BYTES)
}

/// The Bytes view a payload window page draws.
fn payload_view(page: &mut Page) -> Option<&mut ByteView> {
    page.blocks.iter_mut().find_map(|block| match block {
        Block::Bytes { views, .. } => views.first_mut(),
        _ => None,
    })
}

/// Marks each token in the instant payload windows it lies in, so a
/// window's Bytes view shows which of its bytes the evidence pages read
/// (D25). A token crossing windows is marked in each. A window keeps its
/// first [`MAX_BYTE_SEGMENTS`] marks in byte order, each apart from the one
/// before; a mark that overlaps an earlier one is left out.
pub(crate) fn mark_payload_tokens(
    document: &mut InspectionDocumentV1,
    tokens: &[PayloadToken],
    mut check: impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<(), AdapterFailure> {
    let mut marks: Vec<(usize, ByteSegment)> = Vec::new();
    for token in tokens {
        let mut window = token.range.start / RAW_WINDOW * RAW_WINDOW;
        while window < token.range.end {
            check()?;
            let id = payload_id(token.ordinal, window);
            let found = document
                .pages
                .iter_mut()
                .enumerate()
                .find(|(_, page)| page.id == id)
                .and_then(|(index, page)| Some((index, payload_view(page)?.length)));
            if let Some((page, length)) = found {
                let start = token.range.start.max(window) - window;
                let end = token
                    .range
                    .end
                    .min(window.saturating_add(usize::try_from(length).unwrap_or(usize::MAX)))
                    .saturating_sub(window);
                if start < end {
                    marks.try_reserve(1).map_err(|_| quote_failure())?;
                    marks.push((
                        page,
                        ByteSegment::new(
                            token.label.clone(),
                            start as u64,
                            (end - start) as u64,
                            ByteTone::Values,
                        ),
                    ));
                }
            }
            window += RAW_WINDOW;
        }
    }
    marks.sort_unstable_by_key(|(page, mark)| (*page, mark.offset, mark.length));
    let mut first = 0;
    while first < marks.len() {
        check()?;
        let page = marks[first].0;
        let last = first
            + marks[first..]
                .iter()
                .take_while(|(other, _)| *other == page)
                .count();
        let Some(view) = document.pages.get_mut(page).and_then(payload_view) else {
            return Err(quote_failure());
        };
        let mut merged = Vec::new();
        merged
            .try_reserve_exact(view.ranges.len() + (last - first))
            .map_err(|_| quote_failure())?;
        merged.extend(std::mem::take(&mut view.ranges));
        for (_, mark) in &mut marks[first..last] {
            merged.push(std::mem::replace(
                mark,
                ByteSegment::new(String::new(), 0, 0, ByteTone::Values),
            ));
        }
        merged.sort_unstable_by_key(|mark| (mark.offset, mark.length));
        let (mut end, mut kept) = (0, 0);
        merged.retain(|mark| {
            let keep = kept < MAX_BYTE_SEGMENTS && mark.offset >= end;
            if keep {
                end = mark.offset + mark.length;
                kept += 1;
            }
            keep
        });
        view.ranges = merged;
        first = last;
    }
    Ok(())
}

pub(crate) fn append<'a>(
    document: &mut InspectionDocumentV1,
    timeline: &ActiveTimeline,
    mut payload: impl FnMut(TableMemberId) -> Result<&'a [u8], AdapterFailure>,
    mut check: impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<(), AdapterFailure> {
    check()?;
    // An uncaptured timeline's reason is the landing page's Rows card (D19).
    if let Scope::PropertiesOnly(_) = timeline.scope {
        return Ok(());
    }
    document.title = "Hudi active metadata".into();
    let start_page = document.pages.len();
    if let Some(overview) = document.pages.first_mut() {
        overview.title = "Captured Hudi metadata".into();
        overview.breadcrumbs = vec![Breadcrumb::with_icon("Captured Hudi metadata", TARGET)];
        overview.kind = Some("Hudi metadata".into());
        for block in &mut overview.blocks {
            if let Block::KeyValues {
                rows,
                layout: Some(KeyValuesLayout::Metrics),
                ..
            } = block
            {
                for row in rows {
                    if row.label == "Evidence scope" {
                        row.value = Value::text("Active metadata only");
                    }
                }
            }
            if let Block::KeyValues { rows, .. } = block {
                for row in rows {
                    if row.label == "Snapshot" {
                        row.value = Value::absent("Not captured from the active timeline alone");
                    }
                }
            }
        }
        overview.blocks.push(facts(
            "Active metadata",
            vec![KeyValueRow::new(
                "Captured active namespace",
                link("timeline-0".into(), "Active timeline declarations".into()),
            )],
            BlockProvenance::DecoderNative,
        ));
    }
    let parsed = timeline_capture::view(timeline, &mut check)?;
    let mut picture = action_picture(parsed.entries().iter().map(|entry| entry.declaration()))?;
    for offset in (0..timeline.entries.len().max(1)).step_by(WINDOW) {
        check()?;
        let end = offset.saturating_add(WINDOW).min(timeline.entries.len());
        let selected = &timeline.entries[offset..end];
        let mut blocks = vec![properties_facts(
            "Captured active namespace",
            vec![
                KeyValueRow::new("Namespace", Value::text(timeline.directory)),
                KeyValueRow::new(
                    "Namespace observation",
                    Value::text(if timeline.scope == Scope::Absent {
                        "absent from captured metadata directory"
                    } else {
                        "complete bounded immediate listing"
                    }),
                ),
                KeyValueRow::new(
                    "Original listing entries",
                    Value::count(timeline.entries.len() as u64),
                ),
                KeyValueRow::new(
                    "Captured canonical payloads",
                    Value::count(timeline.payloads as u64),
                ),
                KeyValueRow::new(
                    "Captured payload bytes",
                    Value::bytes(timeline.payload_bytes as u64),
                ),
            ],
        )];
        // The first page draws the timeline's picture after its figures.
        if let Some(block) = picture.take() {
            blocks.try_reserve(1).map_err(|_| quote_failure())?;
            blocks.insert(0, block);
        }
        // Every window opens with the namespace's figures (D26).
        blocks.try_reserve(1).map_err(|_| quote_failure())?;
        blocks.insert(
            0,
            page_figures(
                "Active timeline",
                HISTORY,
                vec![
                    KeyValueRow::new(
                        "Listing entries",
                        Value::count(timeline.entries.len() as u64),
                    )
                    .with_icon(HISTORY)
                    .with_detail("In the active namespace"),
                    KeyValueRow::new("Captured payloads", Value::count(timeline.payloads as u64))
                        .with_icon(COMMIT)
                        .with_detail("Canonical instant members"),
                    KeyValueRow::new("Payload bytes", Value::bytes(timeline.payload_bytes as u64))
                        .with_icon(COMMIT)
                        .with_detail("Captured at Open"),
                ],
            ),
        );
        let mut rows = Vec::with_capacity(selected.len());
        for entry in selected {
            check()?;
            let declaration = parsed.entries()[entry.ordinal].declaration();
            let (requested, completed, action, state) = match declaration {
                TimelineNameDeclaration::Instant(value) => (
                    Value::text(value.requested().as_str()),
                    completion(value.completion()),
                    Value::text(value.action().as_str()),
                    Value::text(match value.state() {
                        InstantState::Requested => "Requested filename",
                        InstantState::Inflight => "Inflight filename",
                        InstantState::Completed => "Completed filename",
                    }),
                ),
                TimelineNameDeclaration::Other => (
                    Value::absent("not an instant-name declaration"),
                    Value::absent("not declared"),
                    Value::absent("not declared"),
                    Value::absent("not declared"),
                ),
            };
            rows.push(vec![
                cell(&entry.name),
                requested,
                completed,
                action,
                state,
                Value::text(match entry.kind {
                    LocalSourceEntryKind::File => "File",
                    LocalSourceEntryKind::Directory => "Directory",
                }),
                if entry.kind == LocalSourceEntryKind::File {
                    if entry.witness.length <= prisena_model::document::MAX_EXACT_INTEGER {
                        Value::bytes(entry.witness.length)
                    } else {
                        Value::absent(format!(
                            "Observed native length {} bytes is outside exact numeric display range",
                            entry.witness.length,
                        ))
                    }
                } else {
                    Value::absent("directory; no file-size fact")
                },
                if entry.payload.is_some() {
                    link(payload_id(entry.ordinal, 0), "Captured raw payload".into())
                } else {
                    Value::absent("not selected as a canonical instant payload")
                },
            ]);
        }
        blocks.push(Block::Table {
            title: Some("Original active namespace entries".into()),
            columns: vec![
                column("name", "Original name", ValueKind::Text),
                column("requested", "Requested declaration", ValueKind::Text),
                column("completion", "Completion declaration", ValueKind::Text),
                column("action", "Declared action", ValueKind::Text),
                column("state", "Declared state", ValueKind::Text),
                column("kind", "Native kind", ValueKind::Text),
                column("bytes", "Observed member bytes", ValueKind::Bytes),
                column("payload", "Captured payload", ValueKind::Link),
            ],
            rows,
            total: Some(timeline.entries.len() as u64),
            offset: Some(offset as u64),
            previous: None,
            more: None,
            tool: None,
            icon: Some("dataFile".into()),
            tone: None,
            provenance: Some(BlockProvenance::DecoderNative),
        });
        // A name its cell shows is read there; only one it cannot is read
        // again as its bytes (D25).
        for entry in selected.iter().filter(|entry| !shown(&entry.name)) {
            check()?;
            blocks.push(Block::Code {
                title: Some(format!(
                    "Original basename UTF-8 bytes (hex) · listing entry {}",
                    entry.ordinal
                )),
                language: "text".into(),
                text: hex_of(entry.name.as_bytes()),
                tool: None,
                icon: Some("dataFile".into()),
                tone: None,
                provenance: Some(BlockProvenance::DecoderNative),
            });
        }
        let mut page = metadata_page(
            format!("timeline-{offset}"),
            format!("Active namespace · entries {offset}–{end}"),
            blocks,
        );
        page.actions = paging("timeline", offset, timeline.entries.len(), WINDOW);
        document.pages.push(page);
    }
    for entry in &timeline.entries {
        check()?;
        let Some(member) = entry.payload else {
            continue;
        };
        let bytes = payload(member)?;
        let json = member_json(bytes);
        for offset in (0..bytes.len().max(1)).step_by(RAW_WINDOW) {
            check()?;
            document
                .pages
                .push(payload_page(timeline, entry, bytes, offset, json));
        }
    }
    if let Some(overview) = document.outline.first_mut() {
        overview.label = "Captured Hudi metadata".into();
    }
    for page in &document.pages[start_page..] {
        document.outline.push(OutlineNode {
            id: page.id.clone(),
            label: page.title.clone(),
            page_id: Some(page.id.clone()),
            icon: page.icon.clone(),
            ..Default::default()
        });
    }
    check()?;
    Ok(())
}

#[cfg(test)]
#[path = "document_timeline_tests.rs"]
mod tests;
