//! Ignored, repeatable measurements of the metadata tables' batch builds
//! (plugin follow-up phase 2), not a throughput assertion or a product test.
//!
//! The probe writes synthetic Parquet files into `PRISENA_PROBE_FIXTURE_DIR`
//! (never the tracked test data), captures each under the shipped
//! `ParquetOpenBudget`, and times every metadata table's batch build directly,
//! with the build's Arrow memory. Near the Page and Column Chunk caps it
//! records which sizes the default budget actually retains: a size is called
//! retainable only when its capture succeeded, and a larger size is captured
//! too, so the bound is bracketed by two real captures rather than
//! extrapolated. It also writes `manifest.json` for the Worker's end-to-end
//! Query probe. Run it through `scripts/probe-plugin-runtime.py --stages
//! metadata`; its record names files, never paths.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use datafusion::arrow::array::{ArrayRef, Int64Array, StringArray};
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::parquet::arrow::ArrowWriter;
use datafusion::parquet::file::properties::{EnabledStatistics, WriterProperties};
use serde_json::{Value, json};

use crate::metadata_tables::METADATA_TABLES;
use crate::{ParquetOpenBudget, ParquetSubject, inspect_parquet_file_with_policy};

/// One synthetic file's shape: every Column Chunk holds `rows_per_group /
/// rows_per_page` data Pages and no dictionary Page.
#[derive(Clone, Debug)]
struct Shape {
    name: String,
    row_groups: usize,
    int_columns: usize,
    text_columns: usize,
    rows_per_group: usize,
    rows_per_page: usize,
    page_statistics: bool,
    /// Whether the Worker probe runs its Query corpus on this file.
    queried: bool,
}

impl Shape {
    fn columns(&self) -> usize {
        self.int_columns + self.text_columns
    }

    fn column_chunks(&self) -> usize {
        self.row_groups * self.columns()
    }

    fn pages(&self) -> usize {
        self.column_chunks() * self.rows_per_group.div_ceil(self.rows_per_page)
    }

    fn file_name(&self) -> String {
        format!("{}.parquet", self.name)
    }

    fn facts(&self) -> Value {
        json!({
            "row_groups": self.row_groups,
            "int64_columns": self.int_columns,
            "utf8_columns": self.text_columns,
            "rows_per_row_group": self.rows_per_group,
            "rows_per_page": self.rows_per_page,
            "dictionary": false,
            "statistics": if self.page_statistics { "page" } else { "chunk" },
            "compression": "uncompressed",
            "expected_column_chunks": self.column_chunks(),
            "expected_pages": self.pages(),
        })
    }
}

fn setting(name: &str, default: usize, maximum: usize) -> usize {
    let value = std::env::var(name)
        .ok()
        .map(|value| value.parse::<usize>().expect("a probe setting is a number"))
        .unwrap_or(default);
    assert!(
        value > 0 && value <= maximum,
        "{name} is outside its explicit bound"
    );
    value
}

/// Write `shape` to `path`, one batch per Row Group. The writer is
/// deterministic, so every run writes the same bytes.
fn write_fixture(path: &Path, shape: &Shape) {
    let fields = (0..shape.int_columns)
        .map(|column| Field::new(format!("c{column:02}"), DataType::Int64, false))
        .chain(
            (0..shape.text_columns)
                .map(|column| Field::new(format!("t{column:02}"), DataType::Utf8, false)),
        )
        .collect::<Vec<_>>();
    let schema = Arc::new(Schema::new(fields));
    let properties = WriterProperties::builder()
        .set_max_row_group_row_count(Some(shape.rows_per_group))
        .set_data_page_row_count_limit(shape.rows_per_page)
        .set_write_batch_size(shape.rows_per_page)
        .set_dictionary_enabled(false)
        .set_statistics_enabled(if shape.page_statistics {
            EnabledStatistics::Page
        } else {
            EnabledStatistics::Chunk
        })
        .build();
    let file = std::fs::File::create(path).expect("the fixture file is created");
    let mut writer = ArrowWriter::try_new(file, Arc::clone(&schema), Some(properties))
        .expect("the fixture writer starts");
    for group in 0..shape.row_groups {
        let first = group * shape.rows_per_group;
        let rows = first..first + shape.rows_per_group;
        let columns = (0..shape.int_columns)
            .map(|column| {
                Arc::new(Int64Array::from_iter_values(
                    rows.clone().map(|row| (row * 31 + column) as i64),
                )) as ArrayRef
            })
            .chain((0..shape.text_columns).map(|column| {
                Arc::new(StringArray::from_iter_values(
                    rows.clone().map(|row| format!("v{column:02}-{row:010}")),
                )) as ArrayRef
            }))
            .collect::<Vec<_>>();
        let batch = RecordBatch::try_new(Arc::clone(&schema), columns).expect("a fixture batch");
        writer.write(&batch).expect("the fixture batch is written");
    }
    writer.close().expect("the fixture footer is written");
}

/// An Open failure as the budget it exceeded and its numbers; any other
/// failure only as its kind, so the record never carries text that could
/// name a path.
fn classify(error: &str) -> Value {
    const EXCEEDED: &str = "Open budget exceeded for ";
    if error.contains("Open budget for aggregate Parquet physical Pages was exhausted") {
        return json!({"kind": "openBudgetExceeded", "budget": "Parquet physical Pages"});
    }
    match error
        .find(EXCEEDED)
        .map(|start| &error[start + EXCEEDED.len()..])
    {
        Some(rest) => {
            let (label, numbers) = rest.split_once(':').unwrap_or((rest, ""));
            let number = |prefix: &str| {
                numbers
                    .split(',')
                    .find_map(|part| part.trim().strip_prefix(prefix))
                    .and_then(|value| value.trim().parse::<u64>().ok())
            };
            json!({"kind": "openBudgetExceeded", "budget": label,
                "attempted": number("attempted "), "limit": number("limit ")})
        }
        None => json!({"kind": "otherOpenFailure"}),
    }
}

/// Capture `path` under the shipped budget, recording what it retained or
/// why it refused.
fn capture(path: &Path) -> (Value, Option<ParquetSubject>) {
    let started = Instant::now();
    let outcome = inspect_parquet_file_with_policy(path, 0, &ParquetOpenBudget::default());
    let capture_ms = started.elapsed().as_secs_f64() * 1000.0;
    match outcome {
        Ok((subject, _)) => {
            let counts = subject.structure_counts();
            let facts = json!({
                "retained": true,
                "capture_ms": capture_ms,
                "row_groups": counts.row_groups,
                "column_chunks": counts.column_chunks,
                "pages": counts.pages,
                "retained_bytes": subject.retained_bytes(),
                "offset_index_retained_bytes": subject.offset_index_retained_bytes(),
                "metadata_source_read_bytes": subject.metadata_source_read_bytes(),
            });
            (facts, Some(subject))
        }
        Err(error) => (
            json!({"retained": false, "capture_ms": capture_ms, "refusal": classify(&error)}),
            None,
        ),
    }
}

/// Time `rounds` builds of every metadata table of `subject`.
fn time_builds(subject: &ParquetSubject, rounds: usize) -> Value {
    let retained = subject.retained_bytes() as f64;
    let tables = METADATA_TABLES
        .iter()
        .map(|table| {
            let mut samples = Vec::with_capacity(rounds);
            let mut rows = 0;
            let mut memory = 0;
            let mut columns = Vec::new();
            for _ in 0..rounds {
                let started = Instant::now();
                let batch = (table.batch)(subject).expect("the metadata table builds");
                samples.push(started.elapsed().as_secs_f64() * 1000.0);
                rows = batch.num_rows();
                memory = batch.get_array_memory_size();
                columns = batch
                    .schema()
                    .fields()
                    .iter()
                    .zip(batch.columns())
                    .map(|(field, column)| {
                        json!({"column": field.name(), "bytes": column.get_array_memory_size()})
                    })
                    .collect();
            }
            // Projected builds (follow-up phase 3): none, one and three
            // columns, as a `COUNT(*)`, a narrow and a filtered scan ask.
            let projected = [vec![], vec![0], vec![0, 1, 2]]
                .into_iter()
                .map(|projection| {
                    let mut samples = Vec::with_capacity(rounds);
                    let mut memory = 0;
                    let mut built_rows = 0;
                    for _ in 0..rounds {
                        let started = Instant::now();
                        let batch = (table.projected)(subject, &projection)
                            .expect("the projected metadata table builds");
                        samples.push(started.elapsed().as_secs_f64() * 1000.0);
                        memory = batch.get_array_memory_size();
                        built_rows = batch.num_rows();
                    }
                    json!({
                        "projection": projection,
                        "rows": built_rows,
                        "array_memory_bytes": memory,
                        "build_ms": samples,
                    })
                })
                .collect::<Vec<_>>();
            json!({
                "table": table.name,
                "rows": rows,
                "array_memory_bytes": memory,
                "array_memory_to_retained_ratio": memory as f64 / retained,
                "build_ms": samples,
                "column_bytes": columns,
                "projected": projected,
            })
        })
        .collect::<Vec<_>>();
    Value::Array(tables)
}

/// Write `shape`, capture it and, when it is retained, time its builds.
/// Returns the record and the retained bytes per Column Chunk.
fn measure(directory: &Path, shape: &Shape, rounds: usize) -> (Value, Option<f64>) {
    let path = directory.join(shape.file_name());
    let started = Instant::now();
    write_fixture(&path, shape);
    let write_ms = started.elapsed().as_secs_f64() * 1000.0;
    let bytes = std::fs::read(&path).expect("the fixture reads back");
    let (outcome, subject) = capture(&path);
    let builds = subject.as_ref().map(|subject| {
        let counts = subject.structure_counts();
        assert_eq!(counts.column_chunks, shape.column_chunks(), "{shape:?}");
        assert_eq!(counts.pages, shape.pages(), "{shape:?}");
        time_builds(subject, rounds)
    });
    let per_chunk = subject.as_ref().map(|subject| {
        subject.retained_bytes() as f64 / subject.structure_counts().column_chunks as f64
    });
    let record = json!({
        "fixture": shape.name,
        "file": shape.file_name(),
        "synthetic": true,
        "shape": shape.facts(),
        "file_bytes": bytes.len(),
        "fnv1a64": format!("{:016x}", prisena_model::fnv1a(&bytes)),
        "write_ms": write_ms,
        "capture": outcome,
        "builds": builds,
        "queried": shape.queried && subject.is_some(),
    });
    (record, per_chunk)
}

/// The tracked canonical fixture, captured and timed in place.
fn canonical(rounds: usize) -> Value {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/prisena-demo.parquet");
    let bytes = std::fs::read(&path).expect("the canonical fixture reads");
    let (outcome, subject) = capture(&path);
    let subject = subject.expect("the canonical fixture is retained");
    json!({
        "fixture": "canonical",
        "file": "test-data/prisena-demo.parquet",
        "synthetic": false,
        "file_bytes": bytes.len(),
        "fnv1a64": format!("{:016x}", prisena_model::fnv1a(&bytes)),
        "capture": outcome,
        "builds": time_builds(&subject, rounds),
        "queried": true,
    })
}

#[test]
#[ignore = "metadata-table build measurements; use scripts/probe-plugin-runtime.py"]
fn runtime_probe_metadata_builds() {
    let directory = PathBuf::from(
        std::env::var_os("PRISENA_PROBE_FIXTURE_DIR")
            .expect("PRISENA_PROBE_FIXTURE_DIR names the synthetic fixture directory"),
    );
    std::fs::create_dir_all(&directory).expect("the fixture directory exists");
    let rounds = setting("PRISENA_PROBE_ROUNDS", 5, 11);
    let near_cap_rounds = rounds.min(3);
    let budget = ParquetOpenBudget::default();
    let mut records = vec![canonical(rounds)];

    // A representative synthetic file: 32 Row Groups of 32 leaf columns, 16
    // Pages each, with Page statistics and an Offset Index.
    let representative = Shape {
        name: "representative".into(),
        row_groups: 32,
        int_columns: 16,
        text_columns: 16,
        rows_per_group: 1_024,
        rows_per_page: 64,
        page_statistics: true,
        queried: true,
    };
    records.push(measure(&directory, &representative, rounds).0);

    // The Page cap: exactly the shipped 500,000 Pages, and one more.
    let page_cap = usize::try_from(budget.pages).unwrap();
    let pages = Shape {
        name: "pages_at_cap".into(),
        row_groups: 2,
        int_columns: 4,
        text_columns: 1,
        rows_per_group: page_cap / 10,
        rows_per_page: 1,
        page_statistics: false,
        queried: true,
    };
    assert_eq!(pages.pages(), page_cap);
    records.push(measure(&directory, &pages, near_cap_rounds).0);
    let over_pages = Shape {
        name: "pages_over_cap".into(),
        row_groups: 1,
        int_columns: 1,
        text_columns: 0,
        rows_per_group: page_cap + 1,
        rows_per_page: 1,
        page_statistics: false,
        queried: false,
    };
    records.push(measure(&directory, &over_pages, 1).0);

    // The Column Chunk cap: 16 leaf columns per Row Group. First the nominal
    // cap; when the retained-byte budget refuses it, a capture of an eighth
    // states the retained bytes per Column Chunk, which only chooses the next
    // two sizes. Their captures decide the bracket.
    let chunk_cap = usize::try_from(budget.column_chunks).unwrap();
    let columns = 16;
    let chunk_shape = |name: &str, row_groups: usize, queried: bool| Shape {
        name: name.into(),
        row_groups,
        int_columns: 12,
        text_columns: 4,
        rows_per_group: 1,
        rows_per_page: 1,
        page_statistics: true,
        queried,
    };
    let (nominal, nominal_per_chunk) = measure(
        &directory,
        &chunk_shape("chunks_at_cap", chunk_cap / columns, true),
        near_cap_rounds,
    );
    records.push(nominal);
    if nominal_per_chunk.is_none() {
        let (sample, per_chunk) = measure(
            &directory,
            &chunk_shape("chunks_sample", chunk_cap / columns / 8, false),
            1,
        );
        records.push(sample);
        let per_chunk = per_chunk.expect("an eighth of the Column Chunk cap is retained");
        let predicted = budget.subject_retained_bytes as f64 / per_chunk / columns as f64;
        let (fit, fit_per_chunk) = measure(
            &directory,
            &chunk_shape("chunks_fit", (predicted * 0.98).floor() as usize, true),
            near_cap_rounds,
        );
        records.push(fit);
        let (over, _) = measure(
            &directory,
            &chunk_shape("chunks_over_fit", (predicted * 1.02).ceil() as usize, false),
            1,
        );
        records.push(over);
        assert!(
            fit_per_chunk.is_some(),
            "the chosen near-cap Column Chunk size was refused"
        );
    }

    let manifest = records
        .iter()
        .filter(|record| record["synthetic"] == true)
        .map(|record| {
            json!({"fixture": record["fixture"], "file": record["file"],
                "file_bytes": record["file_bytes"], "fnv1a64": record["fnv1a64"],
                "queried": record["queried"], "capture": record["capture"]})
        })
        .collect::<Vec<_>>();
    std::fs::write(
        directory.join("manifest.json"),
        serde_json::to_vec_pretty(&json!({"schemaVersion": 1, "fixtures": manifest})).unwrap(),
    )
    .expect("the fixture manifest is written");
    println!(
        "PRISENA_RUNTIME_PROBE {}",
        json!({
            "schemaVersion": 1,
            "kind": "metadata_builds",
            "budget": {
                "subject_retained_bytes": budget.subject_retained_bytes,
                "footer_bytes": budget.footer_bytes,
                "row_groups": budget.row_groups,
                "column_chunks": budget.column_chunks,
                "pages": budget.pages,
                "offset_index_bytes_per_subject": budget.offset_index_bytes_per_subject,
            },
            "rounds": rounds,
            "near_cap_rounds": near_cap_rounds,
            "records": records,
            "scope": "inspect_parquet_file_with_policy under the shipped ParquetOpenBudget (no Job deadline, admission or Host); each metadata table's batch function timed directly",
            "memory": "RecordBatch::get_array_memory_size of each build; RSS not measured",
        })
    );
}
