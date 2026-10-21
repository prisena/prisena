//! Live, bounded index evidence. The automatic Stream detail is one fixed
//! page; separate inventories page through entries and their raw vectors.

use std::io::{self, Read, Seek, SeekFrom};

use prisena_format_plugin_contract::{OperationDiagnosticV1, OperationFailureStage};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext,
};
use prisena_model::document::{
    Block, BlockProvenance, BlockTool, Breadcrumb, KeyValueRow, KeyValuesLayout, LinkTarget,
    MAX_EXACT_INTEGER, OperationRef, Page, PageDescriptor, TableColumn, Value, ValueKind,
};
use prisena_plugin_sdk::document_support::{bounded_utf8, encode_document_page};
use prisena_plugin_sdk::local_source::LocalSource;
use prisena_plugin_sdk::plugin_support::decode;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{OrcAdapter, OrcSession, StreamRequest, document, result};
use prisena_orc::proto::{self, CompressionKind};
use prisena_orc::{
    IndexDetail, IndexKind, IndexPayload, IndexReadBudget, IndexStreamRequest, inspect_index_stream,
};

const WINDOW: usize = 100;
const SOURCE_QUANTUM: usize = 64 * 1024;
// Per admitted LiveRead, under the shared concurrency gate. This is a bound
// on declared simultaneous components, not an RSS or process reservation.
const MAX_WORKING_BYTES: u64 = 72 * 1024 * 1024;
const BYTES: &str = "bytes";
const STREAM: &str = "stream";
const CHECKPOINT: &str = "orc-index-job-checkpoint";

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum View {
    #[default]
    Summary,
    Entries,
    Entry,
    Positions,
    Words,
    Utf8,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Request {
    stripe: u32,
    stream: u32,
    #[serde(default)]
    view: View,
    #[serde(default)]
    entry: Option<u32>,
    #[serde(default)]
    offset: u32,
}

fn fail(code: &str, message: &str) -> AdapterFailure {
    AdapterFailure::new(code, "orc-stream-detail").with_diagnostic(
        OperationDiagnosticV1::public_message(OperationFailureStage::Execution, message),
    )
}

fn index_kind(kind: &str) -> Option<IndexKind> {
    match kind {
        "ROW_INDEX" => Some(IndexKind::RowIndex),
        "BLOOM_FILTER" => Some(IndexKind::BloomFilter),
        "BLOOM_FILTER_UTF8" => Some(IndexKind::BloomFilterUtf8),
        _ => None,
    }
}

pub(super) fn automatic(stripe: u32, stream: u32, kind: &str) -> Option<OperationRef> {
    index_kind(kind).map(|_| {
        operation(&Request {
            stripe,
            stream,
            view: View::Summary,
            entry: None,
            offset: 0,
        })
    })
}

pub(super) fn execute(
    adapter: &OrcAdapter,
    job: AdapterJob,
    context: JobExecutionContext,
) -> Result<AdapterResult, AdapterFailure> {
    let request = decode::<Request>(&job.private_request, "orc-stream-detail")?;
    let session = adapter.session_for_job(&job)?;
    context.authorize_read_attempt()?;
    let access = ReadAccess {
        attempt: &|| context.authorize_read_attempt(),
        complete: &|| context.admit_read_completion(),
    };
    let page = read(
        &session,
        &request,
        &IndexReadBudget::default(),
        &access,
        &mut || context.check_cancelled(),
    )?;
    let encoded = encode_document_page(page)?;
    context.admit_read_completion()?;
    session.source.ensure_unchanged()?;
    if encoded.len() as u64 > job.result_policy.payload_bytes {
        return Err(AdapterFailure::new("resultTooLarge", "orc-stream-detail"));
    }
    Ok(result(encoded))
}

struct ReadAccess<'a> {
    attempt: &'a dyn Fn() -> Result<(), AdapterFailure>,
    complete: &'a dyn Fn() -> Result<(), AdapterFailure>,
}

fn validate(request: &Request, budget: &IndexReadBudget) -> Result<(), AdapterFailure> {
    let valid = match request.view {
        View::Summary => request.entry.is_none() && request.offset == 0,
        View::Entries => request.entry.is_none(),
        View::Entry => request.entry.is_some() && request.offset == 0,
        View::Positions | View::Words | View::Utf8 => request.entry.is_some(),
    };
    if !valid {
        return Err(AdapterFailure::new("invalidRequest", "orc-stream-detail"));
    }
    if request
        .entry
        .is_some_and(|entry| entry as usize >= budget.max_entries)
    {
        return Err(AdapterFailure::new("unknownIndexEntry", "orc"));
    }
    let limit = match request.view {
        View::Entries => budget.max_entries,
        View::Positions => budget.max_positions_per_entry,
        View::Words => budget.max_bitmap_bytes / 8,
        View::Utf8 => budget.max_bitmap_bytes,
        View::Summary | View::Entry => 1,
    };
    if request.offset > 0 && request.offset as usize >= limit {
        return Err(AdapterFailure::new("invalidWindow", "orc-stream-detail"));
    }
    Ok(())
}

fn read(
    session: &OrcSession,
    request: &Request,
    budget: &IndexReadBudget,
    access: &ReadAccess<'_>,
    checkpoint: &mut dyn FnMut() -> Result<(), AdapterFailure>,
) -> Result<Page, AdapterFailure> {
    validate(request, budget)?;
    admit_working(budget)?;
    let stream = session.stream(&StreamRequest {
        stripe: request.stripe,
        stream: request.stream,
    })?;
    let kind = index_kind(&stream.kind).ok_or_else(|| {
        fail(
            "unsupportedStreamDetail",
            "Only ROW_INDEX and Bloom index streams have an index detail decoder",
        )
    })?;
    if matches!(kind, IndexKind::RowIndex) && matches!(request.view, View::Words | View::Utf8)
        || !matches!(kind, IndexKind::RowIndex) && matches!(request.view, View::Positions)
    {
        return Err(AdapterFailure::new("unsupportedDetailView", "orc-index"));
    }
    let compression = match session.inspection.compression.as_str() {
        "NONE" => CompressionKind::None,
        "ZLIB" => CompressionKind::Zlib,
        "SNAPPY" => CompressionKind::Snappy,
        "LZO" => CompressionKind::Lzo,
        "LZ4" => CompressionKind::Lz4,
        "ZSTD" => CompressionKind::Zstd,
        _ => {
            return Err(fail(
                "unsupportedStreamDetail",
                "The captured compression kind has no index detail decoder",
            ));
        }
    };
    checkpoint()?;
    session.source.ensure_unchanged()?;
    let mut reader = SourceReader {
        source: &session.source,
        access,
        offset: 0,
        failure: None,
    };
    let mut checkpoint_failure = None;
    let detail = inspect_index_stream(
        &mut reader,
        session.source.stamp().bytes,
        &IndexStreamRequest {
            offset: stream.offset,
            stored_length: stream.length,
            kind,
            compression,
            block_size: session.inspection.compression_block_size,
        },
        budget,
        &mut || {
            checkpoint().map_err(|failure| {
                checkpoint_failure = Some(failure);
                CHECKPOINT.to_owned()
            })
        },
    );
    if let Some(failure) = checkpoint_failure.or(reader.failure) {
        return Err(failure);
    }
    session.source.ensure_unchanged()?;
    let detail = detail.map_err(|message| fail("orcStreamDetailFailed", &message))?;
    checkpoint()?;
    let page = render(session, request, &detail)?;
    checkpoint()?;
    session.source.ensure_unchanged()?;
    Ok(page)
}

fn admit_working(budget: &IndexReadBudget) -> Result<(), AdapterFailure> {
    let working = budget
        .working_bytes_upper_bound()
        .map_err(|message| fail("orcIndexWorkingLimit", &message))?;
    if working > MAX_WORKING_BYTES {
        return Err(fail(
            "orcIndexWorkingLimit",
            "The ORC index decoder exceeds its fixed 72 MiB component working allowance",
        ));
    }
    Ok(())
}

/// Every delivered read is from the observed descriptor, fenced on both
/// sides by its source witness. The leaf checks cancellation between reads
/// and throughout decompression, protobuf preflight and bit counting.
struct SourceReader<'a> {
    source: &'a LocalSource,
    access: &'a ReadAccess<'a>,
    offset: u64,
    failure: Option<AdapterFailure>,
}

impl Read for SourceReader<'_> {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        let length = output.len().min(SOURCE_QUANTUM).min(
            usize::try_from(self.source.stamp().bytes.saturating_sub(self.offset))
                .unwrap_or(usize::MAX),
        );
        if length == 0 {
            return Ok(0);
        }
        let bytes = (self.access.attempt)()
            .and_then(|()| {
                self.source
                    .read_range(self.offset..self.offset + length as u64)
            })
            .and_then(|bytes| (self.access.complete)().map(|()| bytes))
            .map_err(|failure| {
                self.failure = Some(failure);
                io::Error::other("ORC index source read failed")
            })?;
        output[..length].copy_from_slice(&bytes);
        self.offset += length as u64;
        Ok(length)
    }
}

impl Seek for SourceReader<'_> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        let offset = match position {
            SeekFrom::Start(offset) => i128::from(offset),
            SeekFrom::End(offset) => i128::from(self.source.stamp().bytes) + i128::from(offset),
            SeekFrom::Current(offset) => i128::from(self.offset) + i128::from(offset),
        };
        if !(0..=i128::from(self.source.stamp().bytes)).contains(&offset) {
            return Err(io::Error::other(
                "ORC index seek is outside the observed source",
            ));
        }
        self.offset = offset as u64;
        Ok(self.offset)
    }
}

fn operation(request: &Request) -> OperationRef {
    OperationRef::with_request("orc.stream-detail", json!(request))
}

fn identity(request: &Request) -> (String, String) {
    let prefix = format!("stream-{}-{}", request.stripe, request.stream);
    match request.view {
        View::Summary => (prefix, format!("Stream #{}", request.stream)),
        View::Entries => (format!("{prefix}-entries"), "Index entries".into()),
        View::Entry => (
            format!("{prefix}-entry-{}", request.entry.unwrap()),
            format!("Entry #{}", request.entry.unwrap()),
        ),
        View::Positions => (
            format!("{prefix}-positions-{}", request.entry.unwrap()),
            "Positions".into(),
        ),
        View::Words => (
            format!("{prefix}-words-{}", request.entry.unwrap()),
            "Fixed64 words".into(),
        ),
        View::Utf8 => (
            format!("{prefix}-utf8-{}", request.entry.unwrap()),
            "UTF-8 bitmap bytes".into(),
        ),
    }
}

fn link(request: Request) -> Value {
    let (id, title) = identity(&request);
    Value::icon_link(
        title.clone(),
        LinkTarget::deferred(PageDescriptor {
            id,
            title,
            kind: Some("Index evidence".into()),
            icon: Some(STREAM.into()),
            breadcrumbs: crumbs(&request),
            load: operation(&request),
        }),
        STREAM,
    )
}

fn crumbs(request: &Request) -> Vec<Breadcrumb> {
    let mut crumbs = vec![
        Breadcrumb::with_icon("Stripes", "stripe"),
        Breadcrumb::with_icon(format!("Stripe #{}", request.stripe), "stripe"),
        Breadcrumb::with_icon(format!("Stream #{}", request.stream), STREAM),
    ];
    if !matches!(request.view, View::Summary) {
        crumbs.push(Breadcrumb::with_icon("Index entries", STREAM));
    }
    if let Some(entry) = request.entry {
        crumbs.push(Breadcrumb::with_icon(format!("Entry #{entry}"), STREAM));
    }
    if matches!(request.view, View::Positions | View::Words | View::Utf8) {
        crumbs.push(Breadcrumb::with_icon(identity(request).1, STREAM));
    }
    crumbs
}

fn page(request: &Request, blocks: Vec<Block>) -> Page {
    let (id, title) = identity(request);
    Page {
        id,
        title,
        icon: Some(STREAM.into()),
        kind: Some("Index evidence".into()),
        breadcrumbs: crumbs(request),
        tags: Vec::new(),
        actions: Vec::new(),
        blocks,
        load: None,
        detail: None,
    }
}

fn facts(title: &str, rows: Vec<KeyValueRow>, layout: Option<KeyValuesLayout>) -> Block {
    Block::KeyValues {
        title: Some(title.into()),
        rows,
        layout,
        tool: None,
        icon: Some(
            if matches!(
                layout,
                Some(KeyValuesLayout::Bars | KeyValuesLayout::Series)
            ) {
                BYTES
            } else {
                STREAM
            }
            .into(),
        ),
        tone: None,
        provenance: Some(BlockProvenance::DecoderNative),
    }
}

fn key(label: &str, value: Value) -> KeyValueRow {
    KeyValueRow::new(label, value)
}

fn warning(message: &str) -> Block {
    Block::Warnings {
        items: vec![message.into()],
        tool: None,
        icon: None,
        scope: Some("Index detail".into()),
        tone: None,
        provenance: Some(BlockProvenance::DecoderNative),
    }
}

fn window(offset: u32, total: usize) -> Result<usize, AdapterFailure> {
    let offset = offset as usize;
    if offset == 0 || offset < total {
        Ok(offset)
    } else {
        Err(AdapterFailure::new("invalidWindow", "orc-stream-detail"))
    }
}

fn table(
    title: &str,
    request: &Request,
    columns: Vec<(&str, &str, ValueKind)>,
    rows: Vec<Vec<Value>>,
    total: usize,
) -> Block {
    let next = request.offset as usize + rows.len();
    let mut more = request.clone();
    more.offset = next as u32;
    let mut previous = request.clone();
    previous.offset = request.offset.saturating_sub(WINDOW as u32);
    Block::Table {
        title: Some(title.into()),
        columns: columns
            .into_iter()
            .map(|(id, label, kind)| TableColumn {
                id: id.into(),
                label: label.into(),
                kind,
                level: Some("storedPayload".into()),
                tone: None,
            })
            .collect(),
        rows,
        offset: Some(u64::from(request.offset)),
        total: Some(total as u64),
        more: (next < total).then(|| operation(&more)),
        previous: (request.offset > 0).then(|| operation(&previous)),
        tool: None,
        icon: Some(STREAM.into()),
        tone: None,
        provenance: Some(BlockProvenance::DecoderNative),
    }
}

fn vector_page(
    request: &Request,
    title: &str,
    columns: Vec<(&str, &str, ValueKind)>,
    rows: Vec<Vec<Value>>,
    total: usize,
    note: &str,
) -> Page {
    let offset = request.offset as usize;
    let shown = rows.len();
    page(
        request,
        vec![
            facts(
                "Stored vector",
                vec![key("Elements", Value::count(total as u64))],
                Some(KeyValuesLayout::Metrics),
            ),
            facts(
                "Vector window",
                vec![
                    key(
                        "Earlier elements",
                        Value::count_of(offset as u64, total as u64),
                    ),
                    key("This window", Value::count_of(shown as u64, total as u64)),
                    key(
                        "Later elements",
                        Value::count_of((total - offset - shown) as u64, total as u64),
                    ),
                ],
                Some(KeyValuesLayout::Bars),
            ),
            table(title, request, columns, rows, total),
            warning(note),
        ],
    )
}

fn count(detail: &IndexDetail) -> usize {
    match &detail.payload {
        IndexPayload::RowIndex(index) => index.entry.len(),
        IndexPayload::BloomFilter { index, .. } => index.bloom_filter.len(),
    }
}

fn render(
    session: &OrcSession,
    request: &Request,
    detail: &IndexDetail,
) -> Result<Page, AdapterFailure> {
    match request.view {
        View::Summary => summary(session, request, detail),
        View::Entries => entries(request, detail),
        _ => entry(request, detail),
    }
}

fn summary(
    session: &OrcSession,
    request: &Request,
    detail: &IndexDetail,
) -> Result<Page, AdapterFailure> {
    let mut page = document::stream(
        session,
        &StreamRequest {
            stripe: request.stripe,
            stream: request.stream,
        },
    )?;
    page.detail = None;
    let mut entries = request.clone();
    entries.view = View::Entries;
    page.actions.push(link(entries));
    // Replace the retained projection's explicit absence, preserving its raw
    // extent and the same full-bleed Bytes route.
    for block in &mut page.blocks {
        if let Block::KeyValues { rows, .. } = block {
            for row in rows.iter_mut().filter(|row| row.label == "Decoded entries") {
                row.value = Value::count(count(detail) as u64);
            }
        }
    }
    page.blocks.push(facts(
        "Index read",
        vec![
            key("Source bytes read", Value::bytes(detail.source_bytes)),
            key("Decoded bytes", Value::bytes(detail.decoded_bytes)),
            key(
                "Protobuf materialization allowance",
                Value::bytes(detail.protobuf_bytes),
            ),
        ],
        None,
    ));
    page.blocks.push(warning("Entry ordinals, raw positions and stored statistics are decoded evidence. No row mapping, Bloom membership or index usability has been inferred."));
    Ok(page)
}

fn entries(request: &Request, detail: &IndexDetail) -> Result<Page, AdapterFailure> {
    let total = count(detail);
    let offset = window(request.offset, total)?;
    let mut picture = Vec::new();
    let (columns, rows) = match &detail.payload {
        IndexPayload::RowIndex(index) => {
            let rows = index
                .entry
                .iter()
                .enumerate()
                .skip(offset)
                .take(WINDOW)
                .map(|(ordinal, entry)| {
                    let mut target = request.clone();
                    target.view = View::Entry;
                    target.entry = Some(ordinal as u32);
                    target.offset = 0;
                    picture.push(key(
                        &format!("Entry #{ordinal}"),
                        Value::count(entry.positions.len() as u64),
                    ));
                    vec![
                        link(target),
                        Value::count(entry.positions.len() as u64),
                        optional(
                            entry.statistics.as_ref().and_then(|s| s.number_of_values),
                            |n| Value::text(n.to_string()),
                        ),
                        optional(
                            entry.statistics.as_ref().and_then(|s| s.has_null),
                            Value::boolean,
                        ),
                    ]
                })
                .collect();
            (
                vec![
                    ("entry", "Entry", ValueKind::Link),
                    ("positions", "Positions", ValueKind::Number),
                    ("values", "Values (stored decimal)", ValueKind::Text),
                    ("null", "Has null", ValueKind::Boolean),
                ],
                rows,
            )
        }
        IndexPayload::BloomFilter { summaries, .. } => {
            let rows = summaries
                .iter()
                .enumerate()
                .skip(offset)
                .take(WINDOW)
                .map(|(ordinal, summary)| {
                    let mut target = request.clone();
                    target.view = View::Entry;
                    target.entry = Some(ordinal as u32);
                    target.offset = 0;
                    picture.push(key(
                        &format!("Entry #{ordinal}"),
                        Value::count(summary.word_bit_count + summary.utf8_bit_count.unwrap_or(0)),
                    ));
                    vec![
                        link(target),
                        optional(summary.num_hash_functions, |n| Value::count(u64::from(n))),
                        Value::count(summary.word_bit_count),
                        Value::count(summary.word_set_bits),
                        optional(summary.utf8_bit_count, Value::count),
                        optional(summary.utf8_set_bits, Value::count),
                    ]
                })
                .collect();
            (
                vec![
                    ("entry", "Entry", ValueKind::Link),
                    ("hashes", "Hash functions", ValueKind::Number),
                    ("wordBits", "Fixed64 bits", ValueKind::Number),
                    ("wordSet", "Fixed64 set bits", ValueKind::Number),
                    ("utf8Bits", "UTF-8 bits", ValueKind::Number),
                    ("utf8Set", "UTF-8 set bits", ValueKind::Number),
                ],
                rows,
            )
        }
    };
    let mut blocks = vec![facts(
        "Index",
        vec![key("Entries", Value::count(total as u64))],
        Some(KeyValuesLayout::Metrics),
    )];
    blocks.push(if picture.is_empty() {
        facts(
            "Entry parts",
            vec![key("Parts", Value::absent("The index contains no entries"))],
            None,
        )
    } else {
        facts(
            if matches!(detail.payload, IndexPayload::RowIndex(_)) {
                "Position counts in this window"
            } else {
                "Stored bitmap bits in this window"
            },
            picture,
            Some(KeyValuesLayout::Series),
        )
    });
    blocks.push(table("Index entries", request, columns, rows, total));
    blocks.push(warning(if matches!(detail.payload, IndexPayload::RowIndex(_)) {
        "The picture covers this inventory window only. Position vectors are not row ranges. Every page reads and validates this source revision again."
    } else {
        "The picture covers this inventory window only. It sums bits of all declared bitmap encodings as separate stored representations; this is not a unique logical Bloom size or a membership result. Every page reads and validates this source revision again."
    }));
    Ok(page(request, blocks))
}

fn optional<T>(value: Option<T>, draw: impl FnOnce(T) -> Value) -> Value {
    value
        .map(draw)
        .unwrap_or_else(|| Value::absent("Not present in the stored index"))
}

fn entry(request: &Request, detail: &IndexDetail) -> Result<Page, AdapterFailure> {
    let ordinal = request
        .entry
        .ok_or_else(|| AdapterFailure::new("invalidRequest", "orc-index-entry"))?
        as usize;
    match &detail.payload {
        IndexPayload::RowIndex(index) => {
            let entry = index
                .entry
                .get(ordinal)
                .ok_or_else(|| AdapterFailure::new("unknownIndexEntry", "orc"))?;
            if matches!(request.view, View::Positions) {
                let offset = window(request.offset, entry.positions.len())?;
                let rows = entry
                    .positions
                    .iter()
                    .enumerate()
                    .skip(offset)
                    .take(WINDOW)
                    .map(|(ordinal, value)| {
                        vec![Value::count(ordinal as u64), Value::text(value.to_string())]
                    })
                    .collect();
                return Ok(vector_page(
                    request,
                    "Stored positions",
                    vec![
                        ("ordinal", "Ordinal", ValueKind::Number),
                        ("value", "Stored decimal", ValueKind::Text),
                    ],
                    rows,
                    entry.positions.len(),
                    "The picture counts vector elements in this paging window. Positions retain the exact stored integers; encoder-specific roles and row mapping have not been inferred.",
                ));
            }
            if !matches!(request.view, View::Entry) {
                return Err(AdapterFailure::new(
                    "unsupportedDetailView",
                    "orc-row-index",
                ));
            }
            let mut positions = request.clone();
            positions.view = View::Positions;
            let mut page = page(
                request,
                vec![
                    facts(
                        "Entry",
                        vec![key("Positions", Value::count(entry.positions.len() as u64))],
                        Some(KeyValuesLayout::Metrics),
                    ),
                    facts(
                        "Stored vector",
                        vec![key("Positions", Value::count(entry.positions.len() as u64))],
                        Some(KeyValuesLayout::Bars),
                    ),
                    statistics(entry.statistics.as_ref()),
                    warning(
                        "The known statistics fields retain their stored units. Unknown future protobuf fields are not interpreted. Date and timestamp scalars are shown without calendar or timezone interpretation; non-finite floating values stay text. Text uses escaped display representations capped at 4096 UTF-8 bytes, with an ellipsis on truncation.",
                    ),
                ],
            );
            page.actions.push(link(positions));
            Ok(page)
        }
        IndexPayload::BloomFilter { index, summaries } => {
            let entry = index
                .bloom_filter
                .get(ordinal)
                .ok_or_else(|| AdapterFailure::new("unknownIndexEntry", "orc"))?;
            let summary = summaries
                .get(ordinal)
                .ok_or_else(|| AdapterFailure::new("incoherentIndexDetail", "orc-bloom"))?;
            match request.view {
                View::Words => {
                    let offset = window(request.offset, entry.bitset.len())?;
                    let rows = entry
                        .bitset
                        .iter()
                        .enumerate()
                        .skip(offset)
                        .take(WINDOW)
                        .map(|(ordinal, value)| {
                            vec![
                                Value::count(ordinal as u64),
                                Value::code(format!("{value:016x}")),
                                Value::count(u64::from(value.count_ones())),
                            ]
                        })
                        .collect();
                    Ok(vector_page(
                        request,
                        "Stored fixed64 words",
                        vec![
                            ("ordinal", "Word ordinal", ValueKind::Number),
                            ("hex", "Word value (hex)", ValueKind::Code),
                            ("set", "Set bits", ValueKind::Number),
                        ],
                        rows,
                        entry.bitset.len(),
                        "The picture counts vector elements in this paging window. Hex values represent decoded fixed64 integers; source byte offsets and row mapping have not been inferred.",
                    ))
                }
                View::Utf8 => {
                    let bytes = entry.utf8bitset.as_ref().ok_or_else(|| {
                        AdapterFailure::new("detailUnavailable", "orc-bloom-utf8")
                    })?;
                    let offset = window(request.offset, bytes.len())?;
                    let rows = bytes
                        .iter()
                        .enumerate()
                        .skip(offset)
                        .take(WINDOW)
                        .map(|(ordinal, value)| {
                            vec![
                                Value::count(ordinal as u64),
                                Value::code(format!("{value:02x}")),
                                Value::count(u64::from(value.count_ones())),
                            ]
                        })
                        .collect();
                    Ok(vector_page(
                        request,
                        "Stored UTF-8 bitmap bytes",
                        vec![
                            ("ordinal", "Byte ordinal", ValueKind::Number),
                            ("hex", "Byte value (hex)", ValueKind::Code),
                            ("set", "Set bits", ValueKind::Number),
                        ],
                        rows,
                        bytes.len(),
                        "The picture counts vector elements in this paging window. Ordinals count the decoded bitmap bytes. No source offset or membership result has been inferred.",
                    ))
                }
                View::Entry => {
                    let mut rows = vec![
                        key(
                            "Fixed64 set",
                            Value::count_of(summary.word_set_bits, summary.word_bit_count),
                        ),
                        key(
                            "Fixed64 clear",
                            Value::count_of(
                                summary.word_bit_count - summary.word_set_bits,
                                summary.word_bit_count,
                            ),
                        ),
                    ];
                    if let (Some(bits), Some(set)) = (summary.utf8_bit_count, summary.utf8_set_bits)
                    {
                        rows.push(key("UTF-8 set", Value::count_of(set, bits)));
                        rows.push(key("UTF-8 clear", Value::count_of(bits - set, bits)));
                    }
                    let mut properties = facts(
                        "Stored Bloom fields",
                        vec![
                            key(
                                "Hash functions",
                                optional(entry.num_hash_functions, |n| Value::count(u64::from(n))),
                            ),
                            key("Fixed64 words", Value::count(entry.bitset.len() as u64)),
                            key(
                                "UTF-8 bytes",
                                optional(entry.utf8bitset.as_ref(), |bytes| {
                                    Value::bytes(bytes.len() as u64)
                                }),
                            ),
                        ],
                        None,
                    );
                    if let Block::KeyValues { tool, .. } = &mut properties {
                        *tool = Some(BlockTool::Properties);
                    }
                    let mut page = page(
                        request,
                        vec![
                            facts(
                                "Bloom",
                                vec![key(
                                    "Hash functions",
                                    optional(entry.num_hash_functions, |n| {
                                        Value::count(u64::from(n))
                                    }),
                                )],
                                Some(KeyValuesLayout::Metrics),
                            ),
                            facts("Decoded bitmap bits", rows, Some(KeyValuesLayout::Bars)),
                            properties,
                            warning(
                                "Fixed64 and UTF-8 encodings remain separate evidence, including when both occur. Bit counts do not establish membership, false-positive rates, row ranges or index usability.",
                            ),
                        ],
                    );
                    let mut words = request.clone();
                    words.view = View::Words;
                    page.actions.push(link(words));
                    if entry.utf8bitset.is_some() {
                        let mut bytes = request.clone();
                        bytes.view = View::Utf8;
                        page.actions.push(link(bytes));
                    }
                    Ok(page)
                }
                _ => Err(AdapterFailure::new("unsupportedDetailView", "orc-bloom")),
            }
        }
    }
}

fn text(value: &str) -> Value {
    let mut escaped = String::new();
    for character in value.chars() {
        if character == '\\' || (character.is_control() && !matches!(character, '\n' | '\t')) {
            escaped.extend(character.escape_default());
        } else {
            escaped.push(character);
        }
    }
    Value::text(bounded_utf8(&escaped, 4096))
}

fn signed(value: i64) -> Value {
    if value.unsigned_abs() <= MAX_EXACT_INTEGER {
        Value::number(value as f64)
    } else {
        Value::text(value.to_string())
    }
}

fn stored_bytes(value: u64) -> Value {
    if value <= MAX_EXACT_INTEGER {
        Value::bytes(value)
    } else {
        Value::text(value.to_string())
    }
}

fn statistics(statistics: Option<&proto::ColumnStatistics>) -> Block {
    let Some(s) = statistics else {
        return facts(
            "Column statistics (known fields)",
            vec![key(
                "Statistics",
                Value::absent("Not present in the stored entry"),
            )],
            None,
        );
    };
    let mut rows = vec![
        key(
            "Number of values",
            optional(s.number_of_values, Value::count),
        ),
        key("Has null", optional(s.has_null, Value::boolean)),
        key(
            "Bytes on disk (stored)",
            optional(s.bytes_on_disk, stored_bytes),
        ),
    ];
    if let Some(s) = &s.int_statistics {
        rows.extend([
            key("Integer minimum", optional(s.minimum, signed)),
            key("Integer maximum", optional(s.maximum, signed)),
            key("Integer sum", optional(s.sum, signed)),
        ]);
    }
    if let Some(s) = &s.double_statistics {
        rows.extend([
            key(
                "Floating minimum",
                optional(s.minimum, |n| Value::text(n.to_string())),
            ),
            key(
                "Floating maximum",
                optional(s.maximum, |n| Value::text(n.to_string())),
            ),
            key(
                "Floating sum",
                optional(s.sum, |n| Value::text(n.to_string())),
            ),
        ]);
    }
    if let Some(s) = &s.string_statistics {
        rows.extend([
            key("String minimum", optional(s.minimum.as_deref(), text)),
            key("String maximum", optional(s.maximum.as_deref(), text)),
            key("String length sum", optional(s.sum, signed)),
            key(
                "String lower bound",
                optional(s.lower_bound.as_deref(), text),
            ),
            key(
                "String upper bound",
                optional(s.upper_bound.as_deref(), text),
            ),
        ]);
    }
    if let Some(s) = &s.decimal_statistics {
        rows.extend([
            key("Decimal minimum", optional(s.minimum.as_deref(), text)),
            key("Decimal maximum", optional(s.maximum.as_deref(), text)),
            key("Decimal sum", optional(s.sum.as_deref(), text)),
        ]);
    }
    if let Some(s) = &s.date_statistics {
        rows.extend([
            key(
                "Date minimum (epoch days)",
                optional(s.minimum, |n| signed(i64::from(n))),
            ),
            key(
                "Date maximum (epoch days)",
                optional(s.maximum, |n| signed(i64::from(n))),
            ),
        ]);
    }
    if let Some(s) = &s.timestamp_statistics {
        rows.extend([
            key("Timestamp minimum (stored ms)", optional(s.minimum, signed)),
            key("Timestamp maximum (stored ms)", optional(s.maximum, signed)),
            key(
                "Timestamp minimum UTC (ms)",
                optional(s.minimum_utc, signed),
            ),
            key(
                "Timestamp maximum UTC (ms)",
                optional(s.maximum_utc, signed),
            ),
            key(
                "Minimum nanos (stored)",
                optional(s.minimum_nanos, |n| signed(i64::from(n))),
            ),
            key(
                "Maximum nanos (stored)",
                optional(s.maximum_nanos, |n| signed(i64::from(n))),
            ),
        ]);
    }
    if let Some(s) = &s.binary_statistics {
        rows.push(key("Binary length sum", optional(s.sum, signed)));
    }
    if let Some(s) = &s.collection_statistics {
        rows.extend([
            key("Minimum children", optional(s.min_children, Value::count)),
            key("Maximum children", optional(s.max_children, Value::count)),
            key("Total children", optional(s.total_children, Value::count)),
        ]);
    }
    if let Some(s) = &s.bucket_statistics {
        rows.extend(
            s.count
                .iter()
                .enumerate()
                .map(|(ordinal, &count)| key(&format!("Bucket #{ordinal}"), Value::count(count))),
        );
    }
    let mut block = facts("Column statistics (known fields)", rows, None);
    if let Block::KeyValues { tool, .. } = &mut block {
        *tool = Some(BlockTool::Properties);
    }
    block
}

#[cfg(test)]
mod tests;
