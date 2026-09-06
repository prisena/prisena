//! Reproducible local Parquet Open measurements, excluding fixture generation.
//!
//! `cargo run --locked -p prisena-core --example measure_parquet_open --
//! --fixture /tmp/prisena-open-100k.parquet --iterations 3`
//!
//! An absent fixture is created with create_new; an existing fixture is reused
//! without modification. Without --fixture, a temporary directory is cleaned up
//! on exit. Use the same binary/profile, fixture and machine for comparisons.
//! These are warm filesystem-cache observations, not release performance claims.
//! `--scenario utf8-200-header-stats` exercises full, untruncated Page statistics;
//! schema, decoded value lengths and every Page's actual statistics are checked
//! before any timing samples are emitted.

use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use datafusion::arrow::array::{ArrayRef, Int32Array, StringArray};
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::parquet::arrow::ArrowWriter;
use datafusion::parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use datafusion::parquet::basic::Compression;
use datafusion::parquet::column::page::PageReader;
use datafusion::parquet::file::properties::{
    EnabledStatistics, ReaderProperties, WriterProperties, WriterVersion,
};
use datafusion::parquet::file::serialized_reader::SerializedPageReader;
use prisena_core::{
    Workbench, close_inspection_session, get_open_attempt, get_parquet_pages, get_row_groups,
    open_parquet_file_with_request,
};
use prisena_model::{CommandResult, OpenBudgetPolicy};
use prisena_parquet::{
    ParquetCaptureControl, ParquetSubject, inspect_parquet_file_with_control,
    inspect_parquet_file_with_policy,
};
use serde::Serialize;
use serde_json::json;

const PAGE_COUNT: usize = 100_000;
const ROW_GROUP_COUNT: usize = 100;
const ROWS_PER_GROUP: usize = PAGE_COUNT / ROW_GROUP_COUNT;
const SCENARIO_METADATA: &str = "prisena.benchmark.parquet-open.scenario";
const MAX_FIXTURE_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Scenario {
    #[default]
    Int32,
    Int32HeaderStats,
    Utf8FortyHeaderStats,
    Utf8TwoHundredHeaderStats,
    Utf8Forty,
}

impl Scenario {
    fn parse(name: &str) -> CommandResult<Self> {
        match name {
            "int32" | "int32-no-header-stats" => Ok(Self::Int32),
            "int32-header-stats" => Ok(Self::Int32HeaderStats),
            "utf8-40-header-stats" => Ok(Self::Utf8FortyHeaderStats),
            "utf8-200-header-stats" => Ok(Self::Utf8TwoHundredHeaderStats),
            "utf8-40-no-header-stats" => Ok(Self::Utf8Forty),
            _ => Err(format!(
                "unknown scenario `{name}`; use int32-no-header-stats, int32-header-stats, utf8-40-header-stats, utf8-200-header-stats, or utf8-40-no-header-stats"
            )),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Int32 => "int32-no-header-stats",
            Self::Int32HeaderStats => "int32-header-stats",
            Self::Utf8FortyHeaderStats => "utf8-40-header-stats",
            Self::Utf8TwoHundredHeaderStats => "utf8-200-header-stats",
            Self::Utf8Forty => "utf8-40-no-header-stats",
        }
    }

    fn utf8_bytes(self) -> Option<usize> {
        match self {
            Self::Utf8Forty | Self::Utf8FortyHeaderStats => Some(40),
            Self::Utf8TwoHundredHeaderStats => Some(200),
            Self::Int32 | Self::Int32HeaderStats => None,
        }
    }

    fn header_stats(self) -> bool {
        matches!(
            self,
            Self::Int32HeaderStats | Self::Utf8FortyHeaderStats | Self::Utf8TwoHundredHeaderStats
        )
    }

    fn data_type(self) -> DataType {
        if self.utf8_bytes().is_some() {
            DataType::Utf8
        } else {
            DataType::Int32
        }
    }
}

#[derive(Default)]
struct HookCounts {
    checkpoints: AtomicU64,
    live_checks: AtomicU64,
    completed_units: AtomicU64,
    total_units: AtomicU64,
    read_requests: AtomicU64,
    read_completions: AtomicU64,
    requested_bytes: AtomicU64,
    delivered_bytes: AtomicU64,
    capture_started: AtomicBool,
    page_read_requests: AtomicU64,
    page_delivered_bytes: AtomicU64,
}

impl ParquetCaptureControl for HookCounts {
    fn check_live(&self) -> CommandResult<()> {
        self.live_checks.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    fn checkpoint(&self, completed_units: u64, total_units: Option<u64>) -> CommandResult<()> {
        self.capture_started.store(true, Ordering::Relaxed);
        self.checkpoints.fetch_add(1, Ordering::Relaxed);
        self.completed_units
            .store(completed_units, Ordering::Relaxed);
        self.total_units
            .store(total_units.unwrap_or(0), Ordering::Relaxed);
        Ok(())
    }

    fn before_metadata_read(&self, bytes: u64) -> CommandResult<()> {
        self.read_requests.fetch_add(1, Ordering::Relaxed);
        self.requested_bytes.fetch_add(bytes, Ordering::Relaxed);
        if self.capture_started.load(Ordering::Relaxed) {
            self.page_read_requests.fetch_add(1, Ordering::Relaxed);
        }
        Ok(())
    }

    fn after_metadata_read(&self, requested: u64, delivered: u64) -> CommandResult<()> {
        if delivered > requested {
            return Err("read completion exceeds the admitted request".to_owned());
        }
        self.read_completions.fetch_add(1, Ordering::Relaxed);
        self.delivered_bytes.fetch_add(delivered, Ordering::Relaxed);
        if self.capture_started.load(Ordering::Relaxed) {
            self.page_delivered_bytes
                .fetch_add(delivered, Ordering::Relaxed);
        }
        Ok(())
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Evidence {
    row_groups: usize,
    column_chunks: usize,
    pages: usize,
    retained_bytes: u64,
    metadata_source_read_bytes: u64,
}

impl Evidence {
    fn validate(&self) -> CommandResult<()> {
        if (self.row_groups, self.column_chunks, self.pages)
            != (ROW_GROUP_COUNT, ROW_GROUP_COUNT, PAGE_COUNT)
        {
            return Err(format!(
                "expected {ROW_GROUP_COUNT} Row Groups, {ROW_GROUP_COUNT} Column Chunks and \
                 {PAGE_COUNT} actual Pages; observed {}/{}/{}",
                self.row_groups, self.column_chunks, self.pages
            ));
        }
        Ok(())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Sample {
    lane: &'static str,
    round: usize,
    warmup: bool,
    open_ms: f64,
    close_ms: f64,
    open_close_ms: f64,
    evidence: Evidence,
}

fn leaf_evidence(subject: &ParquetSubject) -> CommandResult<Evidence> {
    let counts = subject.structure_counts();
    let evidence = Evidence {
        row_groups: counts.row_groups,
        column_chunks: counts.column_chunks,
        pages: counts.pages,
        retained_bytes: subject.retained_bytes(),
        metadata_source_read_bytes: subject.metadata_source_read_bytes(),
    };
    evidence.validate()?;
    Ok(evidence)
}

fn leaf_sample(path: &Path, policy: &OpenBudgetPolicy, round: usize) -> CommandResult<Sample> {
    let started = Instant::now();
    let (subject, overview) =
        inspect_parquet_file_with_policy(path, round as u64, &policy.parquet)?;
    let open_ms = started.elapsed().as_secs_f64() * 1_000.0;
    let evidence = leaf_evidence(&subject)?;
    let closing = Instant::now();
    drop((subject, overview));
    let close_ms = closing.elapsed().as_secs_f64() * 1_000.0;
    Ok(Sample {
        lane: "leaf_noop_control",
        round,
        warmup: round == 0,
        open_ms,
        close_ms,
        open_close_ms: open_ms + close_ms,
        evidence,
    })
}

async fn core_sample(state: &Workbench, path: &Path, round: usize) -> CommandResult<Sample> {
    let request_id = format!("measure-parquet-open-{round}");
    let started = Instant::now();
    let overview =
        open_parquet_file_with_request(state, path.to_owned(), request_id.clone()).await?;
    let open_ms = started.elapsed().as_secs_f64() * 1_000.0;
    let session_id = overview.session_id().to_owned();

    // Evidence collection is deliberately outside the Open and close timers.
    let groups = get_row_groups(state, session_id.clone(), None, 0, 500).await?;
    let mut pages = 0_usize;
    let mut column_chunks = 0_usize;
    for group in &groups.items {
        column_chunks += group.columns;
        for column in 0..group.columns {
            let window = serde_json::to_value(
                get_parquet_pages(state, session_id.clone(), None, group.ordinal, column, 0, 1)
                    .await?,
            )
            .map_err(|error| error.to_string())?;
            pages += usize::try_from(window["total"].as_u64().ok_or("missing Page total")?)
                .map_err(|error| error.to_string())?;
        }
    }
    let attempt = serde_json::to_value(get_open_attempt(state, request_id).await?)
        .map_err(|error| error.to_string())?;
    let progress = &attempt["progress"];
    let evidence = Evidence {
        row_groups: groups.total,
        column_chunks,
        pages,
        retained_bytes: progress["retainedBytes"]
            .as_u64()
            .ok_or("missing retainedBytes")?,
        metadata_source_read_bytes: progress["metadataSourceReadBytes"]
            .as_u64()
            .ok_or("missing metadataSourceReadBytes")?,
    };
    evidence.validate()?;

    let closing = Instant::now();
    if !close_inspection_session(state, &session_id).await {
        return Err("the measured Session was not closed".to_owned());
    }
    drop(overview);
    let close_ms = closing.elapsed().as_secs_f64() * 1_000.0;
    Ok(Sample {
        lane: "core_open_close",
        round,
        warmup: round == 0,
        open_ms,
        close_ms,
        open_close_ms: open_ms + close_ms,
        evidence,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HeaderEvidence {
    declared_scenario: Option<String>,
    data_pages: usize,
    pages_with_header_stats: usize,
    header_bytes_min: u64,
    header_bytes_p50: u64,
    header_bytes_p95: u64,
    header_bytes_max: u64,
    header_bytes_mean: f64,
    total_header_bytes: u64,
    pages_over_64_bytes: usize,
    pages_over_320_bytes: usize,
    validated_value_rows: usize,
}

/// Independent source inspection is outside the timed lanes and hook counters.
/// PageReader explicitly preserves the statistics from the source Page headers;
/// the normal reader default would discard them and could mislabel a fixture.
fn validate_fixture(
    path: &Path,
    subject: &ParquetSubject,
    scenario: Scenario,
) -> CommandResult<HeaderEvidence> {
    let bytes = bytes::Bytes::from(std::fs::read(path).map_err(|error| error.to_string())?);
    let builder = ParquetRecordBatchReaderBuilder::try_new(bytes.clone())
        .map_err(|error| error.to_string())?;
    let schema = builder.schema();
    if schema.fields().len() != 1
        || schema.field(0).name() != "value"
        || *schema.field(0).data_type() != scenario.data_type()
        || schema.field(0).is_nullable()
    {
        return Err(format!(
            "fixture schema does not match scenario {}",
            scenario.name()
        ));
    }
    let declared_scenario = schema.metadata().get(SCENARIO_METADATA).cloned();
    if let Some(declared) = &declared_scenario
        && declared != scenario.name()
    {
        return Err(format!(
            "fixture declares scenario {declared}, requested {}",
            scenario.name()
        ));
    }

    let metadata = Arc::clone(builder.metadata());
    if metadata.num_row_groups() != ROW_GROUP_COUNT {
        return Err("fixture Row Group count does not match the benchmark".to_owned());
    }
    let source = Arc::new(bytes);
    let properties = Arc::new(
        ReaderProperties::builder()
            .set_read_page_statistics(true)
            .build(),
    );
    let mut data_pages = 0;
    let mut pages_with_header_stats = 0;
    let mut payload_bytes = 0_u64;
    let mut chunk_bytes = 0_u64;
    for group in metadata.row_groups() {
        if group.num_columns() != 1
            || group.num_rows() != ROWS_PER_GROUP as i64
            || group.column(0).compression() != Compression::UNCOMPRESSED
        {
            return Err(
                "fixture must have one uncompressed column and 1000 rows per Row Group".to_owned(),
            );
        }
        chunk_bytes += group.column(0).byte_range().1;
        let mut reader = SerializedPageReader::new_with_properties(
            Arc::clone(&source),
            group.column(0),
            ROWS_PER_GROUP,
            None,
            Arc::clone(&properties),
        )
        .map_err(|error| error.to_string())?;
        let mut group_pages = 0;
        while let Some(page) = reader.get_next_page().map_err(|error| error.to_string())? {
            if !page.is_data_page() || page.num_values() != 1 {
                return Err(
                    "fixture requires exactly one value per Data Page and no Dictionary Pages"
                        .to_owned(),
                );
            }
            group_pages += 1;
            data_pages += 1;
            payload_bytes += page.buffer().len() as u64;
            let stats = page.statistics();
            if stats.is_some() != scenario.header_stats() {
                return Err(format!(
                    "actual Page header statistics do not match scenario {}",
                    scenario.name()
                ));
            }
            if let Some(stats) = stats {
                pages_with_header_stats += 1;
                let expected = scenario.utf8_bytes().unwrap_or(4);
                if stats.min_bytes_opt().map(<[u8]>::len) != Some(expected)
                    || stats.max_bytes_opt().map(<[u8]>::len) != Some(expected)
                {
                    return Err(format!(
                        "Page min/max statistics were truncated or do not have the expected {expected} bytes"
                    ));
                }
            }
        }
        if group_pages != ROWS_PER_GROUP {
            return Err("fixture requires exactly 1000 Data Pages per Row Group".to_owned());
        }
    }

    let mut headers = Vec::with_capacity(PAGE_COUNT);
    for group in 0..ROW_GROUP_COUNT {
        for offset in (0..ROWS_PER_GROUP).step_by(500) {
            let page = serde_json::to_value(prisena_parquet::get_parquet_pages(
                subject, group, 0, offset, 500,
            )?)
            .map_err(|error| error.to_string())?;
            for item in page["items"]
                .as_array()
                .ok_or("missing retained Page items")?
            {
                headers.push(
                    item["headerBytes"]
                        .as_u64()
                        .ok_or("missing measured headerBytes")?,
                );
            }
        }
    }
    let total_header_bytes = headers.iter().sum::<u64>();
    if data_pages != PAGE_COUNT
        || headers.len() != PAGE_COUNT
        || total_header_bytes + payload_bytes != chunk_bytes
    {
        return Err(
            "retained header lengths disagree with the source's uncompressed Page extents"
                .to_owned(),
        );
    }

    // UTF-8 40 and UTF-8 200 share the same Arrow schema. Check every decoded
    // value as well as the optional fixture marker before assigning a scenario.
    let reader = builder
        .with_batch_size(4096)
        .build()
        .map_err(|error| error.to_string())?;
    let mut validated_value_rows = 0;
    for batch in reader {
        let batch = batch.map_err(|error| error.to_string())?;
        if batch.column(0).null_count() != 0 {
            return Err("fixture contains a null value".to_owned());
        }
        if let Some(expected) = scenario.utf8_bytes() {
            let values = batch
                .column(0)
                .as_any()
                .downcast_ref::<StringArray>()
                .ok_or("fixture did not decode as UTF-8")?;
            if values
                .iter()
                .any(|value| value.is_none_or(|value| value.len() != expected))
            {
                return Err(format!(
                    "fixture contains a UTF-8 value whose byte length is not {expected}"
                ));
            }
        }
        validated_value_rows += batch.num_rows();
    }
    if validated_value_rows != PAGE_COUNT {
        return Err("fixture decoded row count does not match the scenario".to_owned());
    }
    headers.sort_unstable();
    Ok(HeaderEvidence {
        declared_scenario,
        data_pages,
        pages_with_header_stats,
        header_bytes_min: headers[0],
        header_bytes_p50: headers[(headers.len() * 50).div_ceil(100) - 1],
        header_bytes_p95: headers[(headers.len() * 95).div_ceil(100) - 1],
        header_bytes_max: headers[headers.len() - 1],
        header_bytes_mean: total_header_bytes as f64 / headers.len() as f64,
        total_header_bytes,
        pages_over_64_bytes: headers.iter().filter(|bytes| **bytes > 64).count(),
        pages_over_320_bytes: headers.iter().filter(|bytes| **bytes > 320).count(),
        validated_value_rows,
    })
}

fn generate_fixture(path: &Path, scenario: Scenario) -> CommandResult<()> {
    let file = File::create_new(path).map_err(|error| error.to_string())?;
    let schema = Arc::new(Schema::new_with_metadata(
        vec![Field::new("value", scenario.data_type(), false)],
        HashMap::from([(SCENARIO_METADATA.to_owned(), scenario.name().to_owned())]),
    ));
    let values: ArrayRef = if let Some(length) = scenario.utf8_bytes() {
        let suffix = "x".repeat(length - 8);
        Arc::new(StringArray::from_iter_values(
            (0..PAGE_COUNT).map(|row| format!("{row:08x}{suffix}")),
        ))
    } else {
        Arc::new(Int32Array::from_iter_values(0..PAGE_COUNT as i32))
    };
    let batch = RecordBatch::try_new(Arc::clone(&schema), vec![values])
        .map_err(|error| error.to_string())?;
    let properties = WriterProperties::builder()
        .set_writer_version(WriterVersion::PARQUET_2_0)
        .set_compression(Compression::UNCOMPRESSED)
        .set_dictionary_enabled(false)
        .set_statistics_enabled(EnabledStatistics::Page)
        .set_write_page_header_statistics(scenario.header_stats())
        .set_statistics_truncate_length(None)
        .set_data_page_row_count_limit(1)
        .set_write_batch_size(1)
        .set_max_row_group_row_count(Some(ROWS_PER_GROUP))
        .build();
    let mut writer =
        ArrowWriter::try_new(file, schema, Some(properties)).map_err(|error| error.to_string())?;
    writer.write(&batch).map_err(|error| error.to_string())?;
    writer.close().map_err(|error| error.to_string())?;
    Ok(())
}

fn arguments() -> CommandResult<(Option<PathBuf>, usize, Scenario)> {
    let mut args = std::env::args().skip(1);
    let mut path = None;
    let mut iterations = 3;
    let mut scenario = Scenario::default();
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--fixture" => path = Some(PathBuf::from(args.next().ok_or("--fixture needs a path")?)),
            "--scenario" => {
                scenario = Scenario::parse(&args.next().ok_or("--scenario needs a name")?)?
            }
            "--iterations" => {
                iterations = args
                    .next()
                    .ok_or("--iterations needs a count")?
                    .parse::<usize>()
                    .map_err(|error| error.to_string())?;
            }
            _ => {
                return Err(
                    "usage: measure_parquet_open [--fixture PATH] [--iterations 3..20] [--scenario NAME]".to_owned(),
                );
            }
        }
    }
    if !(3..=20).contains(&iterations) {
        return Err("--iterations must be between 3 and 20".to_owned());
    }
    Ok((path, iterations, scenario))
}

fn print_json(value: &impl Serialize) -> CommandResult<()> {
    println!(
        "{}",
        serde_json::to_string(value).map_err(|error| error.to_string())?
    );
    Ok(())
}

#[tokio::main]
async fn main() -> CommandResult<()> {
    let (requested_path, iterations, scenario) = arguments()?;
    let scratch = requested_path
        .is_none()
        .then(tempfile::tempdir)
        .transpose()
        .map_err(|error| error.to_string())?;
    let path = requested_path
        .unwrap_or_else(|| scratch.as_ref().unwrap().path().join("100k-pages.parquet"));
    let generated = !path.exists();
    if generated {
        generate_fixture(&path, scenario)?;
    }
    let path = path.canonicalize().map_err(|error| error.to_string())?;
    let file_bytes = std::fs::metadata(&path)
        .map_err(|error| error.to_string())?
        .len();
    if file_bytes > MAX_FIXTURE_BYTES {
        return Err("the benchmark fixture exceeds the 256 MiB validation bound".to_owned());
    }
    let policy = OpenBudgetPolicy::default();

    let hooks = Arc::new(HookCounts::default());
    let (subject, _) =
        inspect_parquet_file_with_control(&path, 100, &policy.parquet, hooks.clone())?;
    let evidence = leaf_evidence(&subject)?;
    let header_evidence = validate_fixture(&path, &subject, scenario)?;
    print_json(&json!({
        "kind": "configuration",
        "scenario": scenario.name(),
        "utf8Bytes": scenario.utf8_bytes(),
        "headerStats": scenario.header_stats(),
        "fixture": path,
        "fixtureGeneratedBeforeTiming": generated,
        "fileBytes": file_bytes,
        "profile": if cfg!(debug_assertions) { "dev/debug, not release" } else { "release" },
        "architecture": std::env::consts::ARCH,
        "iterationsPerLane": iterations,
        "warmupsPerLane": 1,
        "order": "alternating leaf/core and core/leaf",
        "timingExcludes": ["fixture generation", "source/scenario validation", "evidence projection", "JSON output"],
        "headerEvidence": header_evidence,
    }))?;
    print_json(&json!({
        "kind": "instrumented_leaf_diagnostic",
        "includedInTimings": false,
        "checkpoints": hooks.checkpoints.load(Ordering::Relaxed),
        "liveChecks": hooks.live_checks.load(Ordering::Relaxed),
        "completedUnits": hooks.completed_units.load(Ordering::Relaxed),
        "totalUnits": hooks.total_units.load(Ordering::Relaxed),
        "readRequests": hooks.read_requests.load(Ordering::Relaxed),
        "readCompletions": hooks.read_completions.load(Ordering::Relaxed),
        "requestedBytes": hooks.requested_bytes.load(Ordering::Relaxed),
        "deliveredBytes": hooks.delivered_bytes.load(Ordering::Relaxed),
        "pageReadRequests": hooks.page_read_requests.load(Ordering::Relaxed),
        "pageDeliveredBytes": hooks.page_delivered_bytes.load(Ordering::Relaxed),
        "readRequestsPerPage": hooks.page_read_requests.load(Ordering::Relaxed) as f64 / evidence.pages as f64,
        "deliveredBytesPerPage": hooks.page_delivered_bytes.load(Ordering::Relaxed) as f64 / evidence.pages as f64,
        "evidence": evidence,
    }))?;
    drop(subject);

    let state = Workbench::with_open_budget_policy(policy.clone())?;
    let mut samples = Vec::new();
    for round in 0..=iterations {
        let pair = if round % 2 == 0 {
            let leaf = leaf_sample(&path, &policy, round)?;
            let core = core_sample(&state, &path, round).await?;
            [leaf, core]
        } else {
            let core = core_sample(&state, &path, round).await?;
            let leaf = leaf_sample(&path, &policy, round)?;
            [core, leaf]
        };
        for sample in pair {
            print_json(&sample)?;
            samples.push(sample);
        }
    }
    for lane in ["leaf_noop_control", "core_open_close"] {
        let mut times = samples
            .iter()
            .filter(|sample| sample.lane == lane && !sample.warmup)
            .map(|sample| sample.open_close_ms)
            .collect::<Vec<_>>();
        times.sort_by(f64::total_cmp);
        let middle = times.len() / 2;
        let median = if times.len().is_multiple_of(2) {
            (times[middle - 1] + times[middle]) / 2.0
        } else {
            times[middle]
        };
        print_json(&json!({
            "kind": "summary", "lane": lane, "samples": times.len(),
            "medianOpenCloseMs": median, "minOpenCloseMs": times[0],
            "maxOpenCloseMs": times[times.len() - 1],
        }))?;
    }
    Ok(())
}
