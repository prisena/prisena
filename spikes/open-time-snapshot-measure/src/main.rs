use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::hint::black_box;
use std::io::{Read, Seek, SeekFrom, Write};
use std::mem::{MaybeUninit, size_of};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use datafusion::arrow::array::{ArrayRef, Int32Array};
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::parquet::arrow::ArrowWriter;
use datafusion::parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use datafusion::parquet::basic::Compression;
use datafusion::parquet::file::properties::{EnabledStatistics, WriterProperties, WriterVersion};
use paimon::io::FileIO;
use paimon::spec::{
    CommitKind, FileKind, Identifier, Manifest, ManifestEntry, ManifestFileMeta, ManifestList,
    Snapshot, TableSchema,
};
use prisena_parquet::{ParquetOverview, ParquetSubject, get_parquet_pages, inspect_parquet_file};
use serde::{Deserialize, Serialize};

type EntryHeader = (FileKind, Vec<u8>, i32, i32);

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("prepare") => {
            let output = required_path(&args, 2, "fixture output directory")?;
            prepare_fixtures(&output).await?;
            println!("{}", output.display());
        }
        Some("measure-parquet") => {
            let label = required(&args, 2, "label")?;
            let path = required_path(&args, 3, "Parquet path")?;
            let repeats = parse_repeats(&args, 4)?;
            let report = measure_parquet(label, &path, repeats)?;
            println!("{}", serde_json::to_string(&report)?);
        }
        Some("measure-paimon") => {
            let label = required(&args, 2, "label")?;
            let path = required_path(&args, 3, "Paimon table path")?;
            let repeats = parse_repeats(&args, 4)?;
            let report = measure_paimon(label, &path, repeats).await?;
            println!("{}", serde_json::to_string(&report)?);
        }
        _ => {
            bail!(
                "usage: open-time-snapshot-measure prepare <dir> | measure-parquet <label> <file> [repeats] | measure-paimon <label> <table> [repeats]"
            );
        }
    }
    Ok(())
}

fn required<'a>(args: &'a [String], index: usize, name: &str) -> Result<&'a str> {
    args.get(index)
        .map(String::as_str)
        .ok_or_else(|| anyhow!("missing {name}"))
}

fn required_path(args: &[String], index: usize, name: &str) -> Result<PathBuf> {
    Ok(PathBuf::from(required(args, index, name)?))
}

fn parse_repeats(args: &[String], index: usize) -> Result<usize> {
    let repeats = args
        .get(index)
        .map(|value| value.parse::<usize>())
        .transpose()
        .context("repeats must be a positive integer")?
        .unwrap_or(1);
    if repeats == 0 {
        bail!("repeats must be positive");
    }
    Ok(repeats)
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum PageKind {
    Dictionary,
    DataPageV1,
    DataPageV2,
    Index,
    Unknown,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum RowRangeSource {
    OffsetIndex,
    PageHeader,
    FlatValueCount,
    Unknown,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct PageEvidence {
    row_group: usize,
    column: usize,
    ordinal: usize,
    #[serde(default)]
    data_page_ordinal: Option<usize>,
    kind: PageKind,
    #[serde(default)]
    encoding: Option<String>,
    offset: u64,
    header_bytes: u64,
    compressed_bytes: u64,
    uncompressed_bytes: u64,
    #[serde(default)]
    num_values: Option<u64>,
    #[serde(default)]
    num_rows: Option<u64>,
    #[serde(default)]
    num_nulls: Option<u64>,
    #[serde(default)]
    first_row_index: Option<u64>,
    #[serde(default)]
    row_count: Option<u64>,
    row_range_source: RowRangeSource,
    preview_available: bool,
    #[serde(default)]
    preview_unavailable_reason: Option<String>,
}

impl PageEvidence {
    fn modeled_bytes(&self) -> u64 {
        let heap = self.encoding.as_ref().map_or(0, String::capacity)
            + self
                .preview_unavailable_reason
                .as_ref()
                .map_or(0, String::capacity);
        u64::try_from(size_of::<Self>() + heap).unwrap_or(u64::MAX)
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageEnvelope {
    total: usize,
    items: Vec<PageEvidence>,
    warnings: Vec<String>,
}

struct RetainedPageCollection {
    pages: Vec<PageEvidence>,
    warnings: Vec<String>,
    unavailable_reason: Option<String>,
}

impl RetainedPageCollection {
    fn modeled_bytes(&self) -> u64 {
        let pages = self
            .pages
            .iter()
            .map(PageEvidence::modeled_bytes)
            .sum::<u64>();
        let warnings = self
            .warnings
            .iter()
            .map(|value| u64::try_from(size_of::<String>() + value.capacity()).unwrap_or(u64::MAX))
            .sum::<u64>();
        let reason = self.unavailable_reason.as_ref().map_or(0, |value| {
            u64::try_from(value.capacity()).unwrap_or(u64::MAX)
        });
        pages.saturating_add(warnings).saturating_add(reason)
    }

    fn projection_100_bytes(&self) -> u64 {
        serde_json::to_vec(&self.pages[..self.pages.len().min(100)])
            .map(|bytes| u64::try_from(bytes.len()).unwrap_or(u64::MAX))
            .unwrap_or(0)
    }
}

#[allow(dead_code)] // The vectors are intentionally retained and observed through black_box.
struct RetainedParquetSnapshot {
    _subject: ParquetSubject,
    _overview: ParquetOverview,
    collections: Vec<RetainedPageCollection>,
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct CaptureFacts {
    source_bytes: u64,
    metadata_evidence_bytes: u64,
    footer_bytes: u64,
    offset_index_bytes: u64,
    page_header_bytes: u64,
    manifest_bytes: u64,
    raw_json_bytes: u64,
    logical_file_opens: u64,
    logical_reads: u64,
    row_groups: u64,
    column_chunks: u64,
    physical_pages: u64,
    unavailable_page_collections: u64,
    manifest_list_artifacts: u64,
    manifest_artifacts: u64,
    manifest_entry_occurrences: u64,
    active_data_files: u64,
    active_parquet_files: u64,
    terminal_data_files: u64,
    modeled_page_bytes: u64,
    modeled_manifest_entry_bytes: u64,
    modeled_identity_bytes: u64,
    projection_100_max_bytes: u64,
}

impl CaptureFacts {
    fn add_parquet(&mut self, other: &Self) {
        self.source_bytes = self.source_bytes.saturating_add(other.source_bytes);
        self.metadata_evidence_bytes = self
            .metadata_evidence_bytes
            .saturating_add(other.metadata_evidence_bytes);
        self.footer_bytes = self.footer_bytes.saturating_add(other.footer_bytes);
        self.offset_index_bytes = self
            .offset_index_bytes
            .saturating_add(other.offset_index_bytes);
        self.page_header_bytes = self
            .page_header_bytes
            .saturating_add(other.page_header_bytes);
        self.logical_file_opens = self
            .logical_file_opens
            .saturating_add(other.logical_file_opens);
        self.logical_reads = self.logical_reads.saturating_add(other.logical_reads);
        self.row_groups = self.row_groups.saturating_add(other.row_groups);
        self.column_chunks = self.column_chunks.saturating_add(other.column_chunks);
        self.physical_pages = self.physical_pages.saturating_add(other.physical_pages);
        self.unavailable_page_collections = self
            .unavailable_page_collections
            .saturating_add(other.unavailable_page_collections);
        self.modeled_page_bytes = self
            .modeled_page_bytes
            .saturating_add(other.modeled_page_bytes);
        self.projection_100_max_bytes = self
            .projection_100_max_bytes
            .max(other.projection_100_max_bytes);
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MeasurementReport {
    label: String,
    target_kind: &'static str,
    repeats: usize,
    first_capture_ms: f64,
    mean_capture_ms: f64,
    mean_materialize_ms: f64,
    rss_before_bytes: u64,
    rss_after_bytes: u64,
    rss_retained_delta_bytes: u64,
    rss_retained_per_snapshot_bytes: f64,
    peak_before_bytes: u64,
    peak_after_bytes: u64,
    peak_increment_bytes: u64,
    heap_in_use_before_bytes: u64,
    heap_in_use_after_bytes: u64,
    heap_retained_delta_bytes: u64,
    heap_retained_per_snapshot_bytes: f64,
    heap_peak_before_bytes: u64,
    heap_peak_after_bytes: u64,
    heap_peak_increment_bytes: u64,
    sampled_heap_peak_bytes: u64,
    sampled_heap_peak_increment_bytes: u64,
    heap_allocator_reserved_after_bytes: u64,
    facts: CaptureFacts,
}

#[derive(Clone, Copy)]
struct MemorySample {
    rss: u64,
    rss_peak: u64,
    heap_in_use: u64,
    heap_peak: u64,
    heap_allocated: u64,
}

struct HeapSampler {
    stop: Arc<AtomicBool>,
    peak: Arc<AtomicU64>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl HeapSampler {
    fn start(initial: u64) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let peak = Arc::new(AtomicU64::new(initial));
        let thread_stop = Arc::clone(&stop);
        let thread_peak = Arc::clone(&peak);
        let thread = std::thread::spawn(move || {
            while !thread_stop.load(Ordering::Relaxed) {
                if let Ok(current) = current_heap_in_use() {
                    thread_peak.fetch_max(current, Ordering::Relaxed);
                }
                std::thread::sleep(Duration::from_micros(500));
            }
        });
        Self {
            stop,
            peak,
            thread: Some(thread),
        }
    }

    fn finish(mut self) -> Result<u64> {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            thread
                .join()
                .map_err(|_| anyhow!("heap sampler thread panicked"))?;
        }
        Ok(self.peak.load(Ordering::Relaxed))
    }
}

struct ParquetCapture {
    snapshot: RetainedParquetSnapshot,
    facts: CaptureFacts,
    source_duration: Duration,
    materialize_duration: Duration,
}

fn capture_parquet(path: &Path) -> Result<ParquetCapture> {
    let source_start = Instant::now();
    let (subject, overview) = inspect_parquet_file(path, 1).map_err(|error| anyhow!(error))?;
    let mut source_duration = source_start.elapsed();
    let mut materialize_duration = Duration::ZERO;
    let mut collections = Vec::with_capacity(
        overview
            .row_group_count
            .saturating_mul(overview.leaf_column_count),
    );
    let mut facts = CaptureFacts {
        source_bytes: overview.file_size,
        footer_bytes: overview.footer_bytes,
        row_groups: u64::try_from(overview.row_group_count).unwrap_or(u64::MAX),
        column_chunks: u64::try_from(
            overview
                .row_group_count
                .saturating_mul(overview.leaf_column_count),
        )
        .unwrap_or(u64::MAX),
        ..CaptureFacts::default()
    };
    let offset_index_bytes = parquet_offset_index_bytes(path)?;
    facts.offset_index_bytes = offset_index_bytes;
    let offset_index_loaded = overview.has_offset_index
        && !overview
            .warnings
            .iter()
            .any(|warning| warning.contains("Offset Index contents were not retained"));
    facts.logical_file_opens = 1 + u64::from(offset_index_loaded);
    facts.logical_reads = 1 + u64::from(offset_index_loaded);

    for row_group in 0..overview.row_group_count {
        for column in 0..overview.leaf_column_count {
            let scan_start = Instant::now();
            let result = get_parquet_pages(&subject, row_group, column, 0, 500);
            source_duration = source_duration.saturating_add(scan_start.elapsed());
            facts.logical_file_opens = facts.logical_file_opens.saturating_add(1);
            let materialize_start = Instant::now();
            match result {
                Ok(page) => {
                    let envelope: PageEnvelope =
                        serde_json::from_value(serde_json::to_value(page)?)?;
                    if envelope.total > 0 && envelope.items.is_empty() {
                        bail!(
                            "Page scanner reported {} items but returned no sample",
                            envelope.total
                        );
                    }
                    let mut pages = Vec::with_capacity(envelope.total);
                    while pages.len() < envelope.total {
                        let take = (envelope.total - pages.len()).min(envelope.items.len());
                        pages.extend(envelope.items[..take].iter().cloned());
                    }
                    for (ordinal, page) in pages.iter_mut().enumerate() {
                        page.ordinal = ordinal;
                    }
                    let page_headers = pages.iter().map(|page| page.header_bytes).sum::<u64>();
                    facts.physical_pages = facts
                        .physical_pages
                        .saturating_add(u64::try_from(pages.len()).unwrap_or(u64::MAX));
                    facts.page_header_bytes = facts.page_header_bytes.saturating_add(page_headers);
                    facts.logical_reads = facts
                        .logical_reads
                        .saturating_add(u64::try_from(pages.len()).unwrap_or(u64::MAX));
                    let collection = RetainedPageCollection {
                        pages,
                        warnings: envelope.warnings,
                        unavailable_reason: None,
                    };
                    facts.modeled_page_bytes = facts
                        .modeled_page_bytes
                        .saturating_add(collection.modeled_bytes());
                    facts.projection_100_max_bytes = facts
                        .projection_100_max_bytes
                        .max(collection.projection_100_bytes());
                    collections.push(collection);
                }
                Err(reason) => {
                    facts.unavailable_page_collections =
                        facts.unavailable_page_collections.saturating_add(1);
                    collections.push(RetainedPageCollection {
                        pages: Vec::new(),
                        warnings: Vec::new(),
                        unavailable_reason: Some(reason),
                    });
                }
            }
            materialize_duration = materialize_duration.saturating_add(materialize_start.elapsed());
        }
    }
    facts.metadata_evidence_bytes = facts
        .footer_bytes
        .saturating_add(facts.offset_index_bytes)
        .saturating_add(facts.page_header_bytes);
    Ok(ParquetCapture {
        snapshot: RetainedParquetSnapshot {
            _subject: subject,
            _overview: overview,
            collections,
        },
        facts,
        source_duration,
        materialize_duration,
    })
}

fn parquet_offset_index_bytes(path: &Path) -> Result<u64> {
    let builder = ParquetRecordBatchReaderBuilder::try_new(File::open(path)?)?;
    let mut total = 0_u64;
    for group in builder.metadata().row_groups() {
        for chunk in group.columns() {
            if let Some(length) = chunk.offset_index_length() {
                total = total.saturating_add(u64::try_from(length).unwrap_or(0));
            }
        }
    }
    Ok(total)
}

fn measure_parquet(label: &str, path: &Path, repeats: usize) -> Result<MeasurementReport> {
    let memory_before = memory_sample()?;
    let sampler = HeapSampler::start(memory_before.heap_in_use);
    let mut snapshots = Vec::with_capacity(repeats);
    let mut facts = None;
    let mut source_times = Vec::with_capacity(repeats);
    let mut materialize_times = Vec::with_capacity(repeats);
    for _ in 0..repeats {
        let capture = capture_parquet(path)?;
        facts.get_or_insert_with(|| capture.facts.clone());
        source_times.push(capture.source_duration);
        materialize_times.push(capture.materialize_duration);
        snapshots.push(capture.snapshot);
    }
    black_box(&snapshots);
    let sampled_heap_peak = sampler.finish()?;
    let memory_after = memory_sample()?;
    report(
        label,
        "parquetFile",
        repeats,
        source_times,
        materialize_times,
        memory_before,
        memory_after,
        sampled_heap_peak,
        facts.unwrap_or_default(),
    )
}

#[derive(Clone)]
struct RetainedManifestEntry {
    header: EntryHeader,
    entry: ManifestEntry,
}

struct RetainedManifestArtifact {
    _file_name: String,
    entries: Vec<RetainedManifestEntry>,
}

#[allow(dead_code)] // The enum owns retained evidence; measurement does not traverse it again.
enum RetainedActiveStructure {
    Parquet(Box<RetainedParquetSnapshot>),
    Terminal(String),
}

#[allow(dead_code)]
struct RetainedActiveFile {
    _identity: Identifier,
    structure: RetainedActiveStructure,
}

#[allow(dead_code)]
struct RetainedPaimonSnapshot {
    _schema_json: String,
    _snapshot_json: String,
    _schema: TableSchema,
    _snapshot: Snapshot,
    _manifest_list_occurrences: Vec<(String, String, ManifestFileMeta)>,
    artifacts: Vec<RetainedManifestArtifact>,
    active_files: Vec<RetainedActiveFile>,
}

struct PaimonCapture {
    snapshot: RetainedPaimonSnapshot,
    facts: CaptureFacts,
    source_duration: Duration,
    materialize_duration: Duration,
}

async fn capture_paimon(table_dir: &Path) -> Result<PaimonCapture> {
    let source_start = Instant::now();
    let latest_text = fs::read_to_string(table_dir.join("snapshot/LATEST"))?;
    let snapshot_id: i64 = latest_text.trim().parse()?;
    let snapshot_path = table_dir.join(format!("snapshot/snapshot-{snapshot_id}"));
    let snapshot_json = fs::read_to_string(&snapshot_path)?;
    let snapshot: Snapshot = serde_json::from_str(&snapshot_json)?;
    let schema_path = table_dir.join(format!("schema/schema-{}", snapshot.schema_id()));
    let schema_json = fs::read_to_string(&schema_path)?;
    let schema: TableSchema = serde_json::from_str(&schema_json)?;
    let location = table_dir
        .to_str()
        .ok_or_else(|| anyhow!("table path is not UTF-8"))?;
    let file_io = FileIO::from_path(location)?.build()?;

    let list_specs = [
        ("base", Some(snapshot.base_manifest_list())),
        ("delta", Some(snapshot.delta_manifest_list())),
        ("changelog", snapshot.changelog_manifest_list()),
    ];
    let mut list_cache: BTreeMap<String, Vec<ManifestFileMeta>> = BTreeMap::new();
    let mut list_occurrences = Vec::new();
    let mut manifest_declarations: BTreeMap<String, ManifestFileMeta> = BTreeMap::new();
    let mut facts = CaptureFacts {
        logical_file_opens: 3,
        logical_reads: 3,
        raw_json_bytes: u64::try_from(snapshot_json.len().saturating_add(schema_json.len()))
            .unwrap_or(u64::MAX),
        ..CaptureFacts::default()
    };
    facts.source_bytes = facts
        .raw_json_bytes
        .saturating_add(u64::try_from(latest_text.len()).unwrap_or(u64::MAX));

    for (role, maybe_name) in list_specs {
        let Some(name) = maybe_name else { continue };
        let metas = if let Some(cached) = list_cache.get(name) {
            cached.clone()
        } else {
            let path = table_dir.join("manifest").join(name);
            let bytes = path.metadata()?.len();
            facts.manifest_bytes = facts.manifest_bytes.saturating_add(bytes);
            facts.source_bytes = facts.source_bytes.saturating_add(bytes);
            facts.logical_file_opens = facts.logical_file_opens.saturating_add(1);
            facts.logical_reads = facts.logical_reads.saturating_add(1);
            let values = ManifestList::read(&file_io, path_string(&path)?).await?;
            list_cache.insert(name.to_string(), values.clone());
            values
        };
        for meta in metas {
            list_occurrences.push((role.to_string(), name.to_string(), meta.clone()));
            manifest_declarations
                .entry(meta.file_name().to_string())
                .or_insert(meta);
        }
    }
    facts.manifest_list_artifacts = u64::try_from(list_cache.len()).unwrap_or(u64::MAX);

    let synthetic_table = snapshot.commit_user() == "prisena-measurement";
    let mut artifacts = Vec::with_capacity(manifest_declarations.len());
    for (file_name, _) in manifest_declarations {
        let path = table_dir.join("manifest").join(&file_name);
        let bytes = path.metadata()?.len();
        facts.manifest_bytes = facts.manifest_bytes.saturating_add(bytes);
        facts.source_bytes = facts.source_bytes.saturating_add(bytes);
        facts.logical_file_opens = facts.logical_file_opens.saturating_add(1);
        facts.logical_reads = facts.logical_reads.saturating_add(1);
        let decoded = Manifest::read(&file_io, path_string(&path)?).await?;
        let entries = decoded
            .into_iter()
            .map(|entry| {
                Ok(RetainedManifestEntry {
                    header: entry_header(&entry, synthetic_table)?,
                    entry,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        facts.manifest_entry_occurrences = facts
            .manifest_entry_occurrences
            .saturating_add(u64::try_from(entries.len()).unwrap_or(u64::MAX));
        artifacts.push(RetainedManifestArtifact {
            _file_name: file_name,
            entries,
        });
    }
    facts.manifest_artifacts = u64::try_from(artifacts.len()).unwrap_or(u64::MAX);

    let metadata_source_duration = source_start.elapsed();
    let merge_start = Instant::now();
    let mut deleted = HashSet::<Identifier>::new();
    for artifact in &artifacts {
        for retained in &artifact.entries {
            if retained.header.0 == FileKind::Delete {
                deleted.insert(entry_identity(retained));
            }
        }
    }
    let mut active = HashMap::<Identifier, ()>::new();
    for artifact in &artifacts {
        for retained in &artifact.entries {
            if retained.header.0 == FileKind::Add {
                let identity = entry_identity(retained);
                if !deleted.contains(&identity) {
                    active.entry(identity).or_insert(());
                }
            }
        }
    }
    facts.active_data_files = u64::try_from(active.len()).unwrap_or(u64::MAX);
    facts.modeled_manifest_entry_bytes = artifacts
        .iter()
        .flat_map(|artifact| &artifact.entries)
        .map(modeled_manifest_entry_bytes)
        .sum();
    facts.modeled_identity_bytes = active.keys().map(modeled_identity_bytes).sum();
    let mut source_duration = metadata_source_duration;
    let mut materialize_duration = merge_start.elapsed();

    let partitioned = !schema.partition_keys().is_empty();
    let mut active_files = Vec::with_capacity(active.len());
    for (identity, ()) in active {
        let item_start = Instant::now();
        let mut item_source = Duration::ZERO;
        let mut item_materialize = Duration::ZERO;
        let extension = Path::new(&identity.file_name)
            .extension()
            .and_then(|value| value.to_str());
        let structure = if partitioned {
            facts.terminal_data_files = facts.terminal_data_files.saturating_add(1);
            RetainedActiveStructure::Terminal("partitioned drill-in is not implemented".to_string())
        } else if extension != Some("parquet") {
            facts.terminal_data_files = facts.terminal_data_files.saturating_add(1);
            RetainedActiveStructure::Terminal("non-Parquet drill-in is not implemented".to_string())
        } else {
            facts.active_parquet_files = facts.active_parquet_files.saturating_add(1);
            let data_path = table_dir
                .join(format!("bucket-{}", identity.bucket))
                .join(&identity.file_name);
            match capture_parquet(&data_path) {
                Ok(capture) => {
                    item_source = capture.source_duration;
                    item_materialize = capture.materialize_duration;
                    facts.add_parquet(&capture.facts);
                    RetainedActiveStructure::Parquet(Box::new(capture.snapshot))
                }
                Err(error) => {
                    facts.terminal_data_files = facts.terminal_data_files.saturating_add(1);
                    RetainedActiveStructure::Terminal(error.to_string())
                }
            }
        };
        active_files.push(RetainedActiveFile {
            _identity: identity,
            structure,
        });
        source_duration = source_duration.saturating_add(item_source);
        let item_overhead = item_start
            .elapsed()
            .saturating_sub(item_source)
            .saturating_sub(item_materialize);
        materialize_duration = materialize_duration
            .saturating_add(item_materialize)
            .saturating_add(item_overhead);
    }
    let summarize_start = Instant::now();
    facts.metadata_evidence_bytes = facts
        .raw_json_bytes
        .saturating_add(facts.manifest_bytes)
        .saturating_add(facts.footer_bytes)
        .saturating_add(facts.offset_index_bytes)
        .saturating_add(facts.page_header_bytes);
    facts.projection_100_max_bytes = facts
        .projection_100_max_bytes
        .max(max_entry_projection_bytes(&artifacts));
    materialize_duration = materialize_duration.saturating_add(summarize_start.elapsed());
    Ok(PaimonCapture {
        snapshot: RetainedPaimonSnapshot {
            _schema_json: schema_json,
            _snapshot_json: snapshot_json,
            _schema: schema,
            _snapshot: snapshot,
            _manifest_list_occurrences: list_occurrences,
            artifacts,
            active_files,
        },
        facts,
        source_duration,
        materialize_duration,
    })
}

fn entry_identity(retained: &RetainedManifestEntry) -> Identifier {
    let file = retained.entry.file();
    Identifier {
        partition: retained.header.1.clone(),
        bucket: retained.header.2,
        level: file.level,
        file_name: file.file_name.clone(),
        extra_files: file.extra_files.clone(),
        embedded_index: file.embedded_index.clone(),
        external_path: file.external_path.clone(),
    }
}

fn entry_header(entry: &ManifestEntry, synthetic_table: bool) -> Result<EntryHeader> {
    if synthetic_table {
        return Ok((FileKind::Add, entry.partition().to_vec(), 0, 1));
    }
    let value = serde_json::to_value(entry)?;
    let kind = match value.get("_KIND").and_then(serde_json::Value::as_i64) {
        Some(0) => FileKind::Add,
        Some(1) => FileKind::Delete,
        other => bail!("unknown manifest entry kind {other:?}"),
    };
    let bucket = value
        .get("_BUCKET")
        .and_then(serde_json::Value::as_i64)
        .and_then(|value| i32::try_from(value).ok())
        .ok_or_else(|| anyhow!("manifest entry has no valid bucket"))?;
    let total = value
        .get("_TOTAL_BUCKETS")
        .and_then(serde_json::Value::as_i64)
        .and_then(|value| i32::try_from(value).ok())
        .ok_or_else(|| anyhow!("manifest entry has no valid total bucket count"))?;
    Ok((kind, entry.partition().to_vec(), bucket, total))
}

fn modeled_manifest_entry_bytes(retained: &RetainedManifestEntry) -> u64 {
    let file = retained.entry.file();
    let mut bytes = size_of::<RetainedManifestEntry>()
        .saturating_add(retained.header.1.capacity())
        .saturating_add(file.file_name.capacity())
        .saturating_add(file.min_key.capacity())
        .saturating_add(file.max_key.capacity())
        .saturating_add(file.key_stats.min_values().len())
        .saturating_add(file.key_stats.max_values().len())
        .saturating_add(
            file.key_stats
                .null_counts()
                .capacity()
                .saturating_mul(size_of::<Option<i64>>()),
        )
        .saturating_add(file.value_stats.min_values().len())
        .saturating_add(file.value_stats.max_values().len())
        .saturating_add(
            file.value_stats
                .null_counts()
                .capacity()
                .saturating_mul(size_of::<Option<i64>>()),
        )
        .saturating_add(
            file.extra_files
                .capacity()
                .saturating_mul(size_of::<String>()),
        )
        .saturating_add(file.extra_files.iter().map(String::capacity).sum::<usize>())
        .saturating_add(file.embedded_index.as_ref().map_or(0, Vec::capacity))
        .saturating_add(file.external_path.as_ref().map_or(0, String::capacity));
    for values in [&file.value_stats_cols, &file.write_cols]
        .into_iter()
        .flatten()
    {
        bytes = bytes
            .saturating_add(values.capacity().saturating_mul(size_of::<String>()))
            .saturating_add(values.iter().map(String::capacity).sum::<usize>());
    }
    u64::try_from(bytes).unwrap_or(u64::MAX)
}

fn modeled_identity_bytes(identity: &Identifier) -> u64 {
    let bytes = size_of::<Identifier>()
        .saturating_add(identity.partition.capacity())
        .saturating_add(identity.file_name.capacity())
        .saturating_add(
            identity
                .extra_files
                .capacity()
                .saturating_mul(size_of::<String>()),
        )
        .saturating_add(
            identity
                .extra_files
                .iter()
                .map(String::capacity)
                .sum::<usize>(),
        )
        .saturating_add(identity.embedded_index.as_ref().map_or(0, Vec::capacity))
        .saturating_add(identity.external_path.as_ref().map_or(0, String::capacity));
    u64::try_from(bytes).unwrap_or(u64::MAX)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EntryProjection<'a> {
    kind: &'static str,
    bucket: i32,
    level: i32,
    file_name: &'a str,
    file_size: i64,
    row_count: i64,
    embedded_index_bytes: Option<usize>,
    extra_file_count: usize,
    external_path: Option<&'a str>,
}

fn max_entry_projection_bytes(artifacts: &[RetainedManifestArtifact]) -> u64 {
    artifacts
        .iter()
        .map(|artifact| {
            let projected = artifact
                .entries
                .iter()
                .take(100)
                .map(|retained| {
                    let file = retained.entry.file();
                    EntryProjection {
                        kind: if retained.header.0 == FileKind::Add {
                            "add"
                        } else {
                            "delete"
                        },
                        bucket: retained.header.2,
                        level: file.level,
                        file_name: &file.file_name,
                        file_size: file.file_size,
                        row_count: file.row_count,
                        embedded_index_bytes: file.embedded_index.as_ref().map(Vec::len),
                        extra_file_count: file.extra_files.len(),
                        external_path: file.external_path.as_deref(),
                    }
                })
                .collect::<Vec<_>>();
            serde_json::to_vec(&projected)
                .map(|bytes| u64::try_from(bytes.len()).unwrap_or(u64::MAX))
                .unwrap_or(0)
        })
        .max()
        .unwrap_or(0)
}

async fn measure_paimon(label: &str, path: &Path, repeats: usize) -> Result<MeasurementReport> {
    let memory_before = memory_sample()?;
    let sampler = HeapSampler::start(memory_before.heap_in_use);
    let mut snapshots = Vec::with_capacity(repeats);
    let mut facts = None;
    let mut source_times = Vec::with_capacity(repeats);
    let mut materialize_times = Vec::with_capacity(repeats);
    for _ in 0..repeats {
        let capture = capture_paimon(path).await?;
        facts.get_or_insert_with(|| capture.facts.clone());
        source_times.push(capture.source_duration);
        materialize_times.push(capture.materialize_duration);
        snapshots.push(capture.snapshot);
    }
    black_box(&snapshots);
    let sampled_heap_peak = sampler.finish()?;
    let memory_after = memory_sample()?;
    report(
        label,
        "paimonTable",
        repeats,
        source_times,
        materialize_times,
        memory_before,
        memory_after,
        sampled_heap_peak,
        facts.unwrap_or_default(),
    )
}

#[allow(clippy::too_many_arguments)]
fn report(
    label: &str,
    target_kind: &'static str,
    repeats: usize,
    source_times: Vec<Duration>,
    materialize_times: Vec<Duration>,
    memory_before: MemorySample,
    memory_after: MemorySample,
    sampled_heap_peak: u64,
    facts: CaptureFacts,
) -> Result<MeasurementReport> {
    let first_capture_ms = source_times
        .first()
        .copied()
        .unwrap_or_default()
        .as_secs_f64()
        * 1_000.0;
    let divisor = repeats as f64;
    let mean_capture_ms = source_times.iter().sum::<Duration>().as_secs_f64() * 1_000.0 / divisor;
    let mean_materialize_ms =
        materialize_times.iter().sum::<Duration>().as_secs_f64() * 1_000.0 / divisor;
    let retained_delta = memory_after.rss.saturating_sub(memory_before.rss);
    let heap_retained_delta = memory_after
        .heap_in_use
        .saturating_sub(memory_before.heap_in_use);
    Ok(MeasurementReport {
        label: label.to_string(),
        target_kind,
        repeats,
        first_capture_ms,
        mean_capture_ms,
        mean_materialize_ms,
        rss_before_bytes: memory_before.rss,
        rss_after_bytes: memory_after.rss,
        rss_retained_delta_bytes: retained_delta,
        rss_retained_per_snapshot_bytes: retained_delta as f64 / divisor,
        peak_before_bytes: memory_before.rss_peak,
        peak_after_bytes: memory_after.rss_peak,
        peak_increment_bytes: memory_after
            .rss_peak
            .saturating_sub(memory_before.rss_peak.max(memory_before.rss)),
        heap_in_use_before_bytes: memory_before.heap_in_use,
        heap_in_use_after_bytes: memory_after.heap_in_use,
        heap_retained_delta_bytes: heap_retained_delta,
        heap_retained_per_snapshot_bytes: heap_retained_delta as f64 / divisor,
        heap_peak_before_bytes: memory_before.heap_peak,
        heap_peak_after_bytes: memory_after.heap_peak,
        heap_peak_increment_bytes: memory_after
            .heap_peak
            .saturating_sub(memory_before.heap_peak.max(memory_before.heap_in_use)),
        sampled_heap_peak_bytes: sampled_heap_peak,
        sampled_heap_peak_increment_bytes: sampled_heap_peak
            .saturating_sub(memory_before.heap_in_use),
        heap_allocator_reserved_after_bytes: memory_after.heap_allocated,
        facts,
    })
}

fn current_heap_in_use() -> Result<u64> {
    #[cfg(target_os = "macos")]
    {
        let mut malloc = MaybeUninit::<libc::malloc_statistics_t>::zeroed();
        unsafe {
            libc::malloc_zone_statistics(libc::malloc_default_zone(), malloc.as_mut_ptr());
        }
        let malloc = unsafe { malloc.assume_init() };
        Ok(malloc.size_in_use as u64)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(0)
    }
}

fn memory_sample() -> Result<MemorySample> {
    #[cfg(target_os = "macos")]
    {
        let mut info = MaybeUninit::<libc::mach_task_basic_info>::zeroed();
        let mut count = libc::MACH_TASK_BASIC_INFO_COUNT;
        #[allow(deprecated)]
        let task = unsafe { libc::mach_task_self_ };
        let result = unsafe {
            libc::task_info(
                task,
                libc::MACH_TASK_BASIC_INFO,
                info.as_mut_ptr().cast::<libc::integer_t>(),
                &mut count,
            )
        };
        if result != libc::KERN_SUCCESS {
            bail!("task_info failed with kern_return_t {result}");
        }
        let info = unsafe { info.assume_init() };
        let resident = unsafe { std::ptr::addr_of!(info.resident_size).read_unaligned() };
        let peak = unsafe { std::ptr::addr_of!(info.resident_size_max).read_unaligned() };
        let mut malloc = MaybeUninit::<libc::malloc_statistics_t>::zeroed();
        unsafe {
            libc::malloc_zone_statistics(libc::malloc_default_zone(), malloc.as_mut_ptr());
        }
        let malloc = unsafe { malloc.assume_init() };
        Ok(MemorySample {
            rss: resident,
            rss_peak: peak,
            heap_in_use: malloc.size_in_use as u64,
            heap_peak: malloc.max_size_in_use as u64,
            heap_allocated: malloc.size_allocated as u64,
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(MemorySample {
            rss: 0,
            rss_peak: 0,
            heap_in_use: 0,
            heap_peak: 0,
            heap_allocated: 0,
        })
    }
}

async fn prepare_fixtures(output: &Path) -> Result<()> {
    if output.exists() {
        bail!("fixture output already exists: {}", output.display());
    }
    fs::create_dir_all(output.join("parquet"))?;
    fs::create_dir_all(output.join("paimon"))?;

    generate_parquet(&output.join("parquet/rows-1.parquet"), 8, 1, 16, 16)?;
    generate_parquet(&output.join("parquet/row-groups-64.parquet"), 8, 64, 1, 1)?;
    generate_parquet(&output.join("parquet/row-groups-512.parquet"), 8, 512, 1, 1)?;
    generate_parquet(&output.join("parquet/columns-64.parquet"), 64, 1, 16, 16)?;
    generate_parquet(&output.join("parquet/columns-512.parquet"), 512, 1, 16, 16)?;
    generate_parquet(&output.join("parquet/pages-1000.parquet"), 1, 1, 1_000, 1)?;
    generate_parquet(
        &output.join("parquet/pages-100000.parquet"),
        1,
        1,
        100_000,
        1,
    )?;
    make_malformed_page(
        &output.join("parquet/rows-1.parquet"),
        &output.join("parquet/malformed-page.parquet"),
    )?;

    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    let clean_table = repo_root.join("test-data/paimon/append_only");
    let base_file = clean_table
        .join("bucket-0")
        .read_dir()?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .find(|path| path.extension().and_then(|value| value.to_str()) == Some("parquet"))
        .ok_or_else(|| anyhow!("append_only has no Parquet data file"))?;
    let (template, template_manifest_meta) = read_template_entry(&clean_table).await?;
    for count in [1_usize, 100, 1_000, 5_000, 20_000] {
        generate_paimon_table(
            &output.join("paimon").join(format!("files-{count}")),
            &clean_table,
            &base_file,
            &template,
            &template_manifest_meta,
            count,
            SyntheticChild::Good,
            0,
        )
        .await?;
    }
    generate_paimon_table(
        &output.join("paimon/missing-child"),
        &clean_table,
        &base_file,
        &template,
        &template_manifest_meta,
        1,
        SyntheticChild::Missing,
        0,
    )
    .await?;
    generate_paimon_table(
        &output.join("paimon/corrupt-child"),
        &clean_table,
        &output.join("parquet/malformed-page.parquet"),
        &template,
        &template_manifest_meta,
        1,
        SyntheticChild::Copied,
        0,
    )
    .await?;
    generate_paimon_table(
        &output.join("paimon/manifest-payload-60mib"),
        &clean_table,
        &base_file,
        &template,
        &template_manifest_meta,
        1,
        SyntheticChild::Good,
        60 * 1_024 * 1_024,
    )
    .await?;
    Ok(())
}

fn generate_parquet(
    path: &Path,
    column_count: usize,
    row_groups: usize,
    rows_per_group: usize,
    page_rows: usize,
) -> Result<()> {
    let fields = (0..column_count)
        .map(|column| Field::new(format!("c{column:04}"), DataType::Int32, false))
        .collect::<Vec<_>>();
    let schema = std::sync::Arc::new(Schema::new(fields));
    let properties = WriterProperties::builder()
        .set_writer_version(WriterVersion::PARQUET_2_0)
        .set_created_by("prisena open-time snapshot measurement".to_string())
        .set_compression(Compression::UNCOMPRESSED)
        .set_dictionary_enabled(false)
        .set_statistics_enabled(EnabledStatistics::Page)
        .set_offset_index_disabled(false)
        .set_data_page_row_count_limit(page_rows)
        .set_data_page_size_limit(1_024)
        .set_write_batch_size(page_rows)
        .set_max_row_group_row_count(Some(rows_per_group))
        .build();
    let mut writer = ArrowWriter::try_new(File::create(path)?, schema.clone(), Some(properties))?;
    for group in 0..row_groups {
        let columns = (0..column_count)
            .map(|column| {
                let values = (0..rows_per_group)
                    .map(|row| {
                        i32::try_from(group.saturating_mul(rows_per_group).saturating_add(row))
                            .unwrap_or(i32::MAX)
                            .wrapping_add(i32::try_from(column).unwrap_or(i32::MAX))
                    })
                    .collect::<Vec<_>>();
                std::sync::Arc::new(Int32Array::from(values)) as ArrayRef
            })
            .collect::<Vec<_>>();
        writer.write(&RecordBatch::try_new(schema.clone(), columns)?)?;
    }
    writer.close()?;
    Ok(())
}

fn make_malformed_page(source: &Path, destination: &Path) -> Result<()> {
    fs::copy(source, destination)?;
    let reader = ParquetRecordBatchReaderBuilder::try_new(File::open(destination)?)?;
    let chunk = &reader.metadata().row_group(0).columns()[0];
    let offset = chunk
        .dictionary_page_offset()
        .unwrap_or_else(|| chunk.data_page_offset());
    let offset = u64::try_from(offset).context("negative Page offset")?;
    drop(reader);
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(destination)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut byte = [0_u8; 1];
    file.read_exact(&mut byte)?;
    byte[0] ^= 0xff;
    file.seek(SeekFrom::Start(offset))?;
    file.write_all(&byte)?;
    Ok(())
}

async fn read_template_entry(table: &Path) -> Result<(ManifestEntry, ManifestFileMeta)> {
    let latest: i64 = fs::read_to_string(table.join("snapshot/LATEST"))?
        .trim()
        .parse()?;
    let snapshot: Snapshot = serde_json::from_str(&fs::read_to_string(
        table.join(format!("snapshot/snapshot-{latest}")),
    )?)?;
    let location = table
        .to_str()
        .ok_or_else(|| anyhow!("template path is not UTF-8"))?;
    let file_io = FileIO::from_path(location)?.build()?;
    for list_name in [
        snapshot.base_manifest_list(),
        snapshot.delta_manifest_list(),
    ] {
        let list_path = table.join("manifest").join(list_name);
        for meta in ManifestList::read(&file_io, path_string(&list_path)?).await? {
            let manifest_path = table.join("manifest").join(meta.file_name());
            let entries = Manifest::read(&file_io, path_string(&manifest_path)?).await?;
            if let Some(entry) = entries.into_iter().next() {
                return Ok((entry, meta));
            }
        }
    }
    bail!("template table has no manifest entry")
}

#[derive(Clone, Copy)]
enum SyntheticChild {
    Good,
    Missing,
    Copied,
}

#[allow(clippy::too_many_arguments)]
async fn generate_paimon_table(
    table: &Path,
    clean_table: &Path,
    base_file: &Path,
    template: &ManifestEntry,
    template_manifest_meta: &ManifestFileMeta,
    file_count: usize,
    child: SyntheticChild,
    embedded_index_bytes: usize,
) -> Result<()> {
    fs::create_dir_all(table.join("schema"))?;
    fs::create_dir_all(table.join("snapshot"))?;
    fs::create_dir_all(table.join("manifest"))?;
    fs::create_dir_all(table.join("bucket-0"))?;
    fs::copy(
        clean_table.join("schema/schema-0"),
        table.join("schema/schema-0"),
    )?;

    let mut payload = if embedded_index_bytes == 0 {
        None
    } else {
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut bytes = Vec::with_capacity(embedded_index_bytes);
        for _ in 0..embedded_index_bytes {
            state ^= state << 7;
            state ^= state >> 9;
            state ^= state << 8;
            bytes.push(state as u8);
        }
        Some(bytes)
    };

    let mut entries = Vec::with_capacity(file_count.min(1_000));
    let mut metas = Vec::new();
    let location = table
        .to_str()
        .ok_or_else(|| anyhow!("synthetic table path is not UTF-8"))?;
    let file_io = FileIO::from_path(location)?.build()?;
    for ordinal in 0..file_count {
        let file_name = format!("data-{ordinal:05}.parquet");
        let destination = table.join("bucket-0").join(&file_name);
        match child {
            SyntheticChild::Good => link_or_copy(base_file, &destination)?,
            SyntheticChild::Missing => {}
            SyntheticChild::Copied => {
                fs::copy(base_file, &destination)?;
            }
        }
        let mut data = template.file().clone();
        data.file_name = file_name;
        data.file_size = i64::try_from(base_file.metadata()?.len()).unwrap_or(i64::MAX);
        data.level = 0;
        data.external_path = None;
        data.extra_files.clear();
        data.embedded_index = payload.take();
        entries.push(ManifestEntry::new(
            FileKind::Add,
            template.partition().to_vec(),
            0,
            1,
            data,
            1,
        ));
        if entries.len() == 1_000 || ordinal + 1 == file_count {
            let manifest_name = format!("manifest-measure-{:05}", metas.len());
            let manifest_path = table.join("manifest").join(&manifest_name);
            Manifest::write(&file_io, path_string(&manifest_path)?, &entries).await?;
            let size = i64::try_from(manifest_path.metadata()?.len()).unwrap_or(i64::MAX);
            metas.push(synthetic_manifest_meta(
                template_manifest_meta,
                manifest_name,
                size,
                i64::try_from(entries.len()).unwrap_or(i64::MAX),
            )?);
            entries.clear();
        }
    }

    let base_list_name = "manifest-list-measure-base";
    let delta_list_name = "manifest-list-measure-delta";
    ManifestList::write(
        &file_io,
        path_string(&table.join("manifest").join(base_list_name))?,
        &metas,
    )
    .await?;
    ManifestList::write(
        &file_io,
        path_string(&table.join("manifest").join(delta_list_name))?,
        &[],
    )
    .await?;
    let snapshot = Snapshot::builder()
        .version(3)
        .id(1)
        .schema_id(0)
        .base_manifest_list(base_list_name.to_string())
        .delta_manifest_list(delta_list_name.to_string())
        .commit_user("prisena-measurement".to_string())
        .commit_identifier(1)
        .commit_kind(CommitKind::APPEND)
        .time_millis(0)
        .total_record_count(Some(i64::try_from(file_count).unwrap_or(i64::MAX)))
        .delta_record_count(Some(i64::try_from(file_count).unwrap_or(i64::MAX)))
        .build();
    fs::write(
        table.join("snapshot/snapshot-1"),
        serde_json::to_vec_pretty(&snapshot)?,
    )?;
    fs::write(table.join("snapshot/LATEST"), b"1")?;
    fs::write(table.join("snapshot/EARLIEST"), b"1")?;
    Ok(())
}

fn synthetic_manifest_meta(
    template: &ManifestFileMeta,
    file_name: String,
    file_size: i64,
    added_files: i64,
) -> Result<ManifestFileMeta> {
    let mut value = serde_json::to_value(template)?;
    let object = value
        .as_object_mut()
        .ok_or_else(|| anyhow!("ManifestFileMeta did not serialize as an object"))?;
    object.insert("_VERSION".to_string(), serde_json::json!(2));
    object.insert("_FILE_NAME".to_string(), serde_json::json!(file_name));
    object.insert("_FILE_SIZE".to_string(), serde_json::json!(file_size));
    object.insert(
        "_NUM_ADDED_FILES".to_string(),
        serde_json::json!(added_files),
    );
    object.insert("_NUM_DELETED_FILES".to_string(), serde_json::json!(0));
    object.insert("_SCHEMA_ID".to_string(), serde_json::json!(0));
    object.insert("_MIN_BUCKET".to_string(), serde_json::json!(0));
    object.insert("_MAX_BUCKET".to_string(), serde_json::json!(0));
    object.insert("_MIN_LEVEL".to_string(), serde_json::json!(0));
    object.insert("_MAX_LEVEL".to_string(), serde_json::json!(0));
    Ok(serde_json::from_value(value)?)
}

fn link_or_copy(source: &Path, destination: &Path) -> Result<()> {
    match fs::hard_link(source, destination) {
        Ok(()) => Ok(()),
        Err(_) => {
            fs::copy(source, destination)?;
            Ok(())
        }
    }
}

fn path_string(path: &Path) -> Result<&str> {
    path.to_str()
        .ok_or_else(|| anyhow!("path is not UTF-8: {}", path.display()))
}
