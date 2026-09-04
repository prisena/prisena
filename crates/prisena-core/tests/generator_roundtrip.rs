//! Opt-in offline release gate for the actual bundled Generator implementation.
//!
//! First prepare resources with `python3 scripts/prepare-generator-runtime.py`;
//! then run `cargo test -p prisena-core --test generator_roundtrip -- --ignored`.
//! The test generates every target into a disposable owned tree, opens through
//! the exact published-output authority and executes ordinary Workbench Queries.

use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

use prisena_core::{
    Workbench, close_inspection_session, generator::open_generated_target, run_query,
};
use prisena_generator::{
    AvroCodec, BloomColumns, CsvLineEnding, CsvQuoteStyle, FormatOptions, GenerationSpec,
    HudiIndexType, JavaRuntime, MetadataStats, OrcCompression, OrcRuntime, OutputFormat,
    PaimonCompression, ParquetCompression, ScaleFactor, StatisticsLevel, TpchTable,
    runtime::{GenerationPhase, GeneratorRuntime},
};
use serde_json::Value;

const OWNER: &str = "generator-roundtrip-window";
static OFFLINE_GATE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct DrainOnDrop(GeneratorRuntime);
impl Drop for DrainOnDrop {
    fn drop(&mut self) {
        self.0.drain_window(OWNER);
    }
}

struct TableContract {
    fields: &'static [&'static str],
    keys: &'static [&'static str],
    integers: &'static [&'static str],
    decimals: &'static [&'static str],
    dates: &'static [&'static str],
    expected_rows: u64,
}
fn contract(table: TpchTable) -> TableContract {
    match table {
        TpchTable::Region => TableContract {
            fields: &["r_regionkey", "r_name", "r_comment"],
            keys: &["r_regionkey"],
            integers: &["r_regionkey"],
            decimals: &[],
            dates: &[],
            expected_rows: 5,
        },
        TpchTable::Nation => TableContract {
            fields: &["n_nationkey", "n_name", "n_regionkey", "n_comment"],
            keys: &["n_nationkey"],
            integers: &["n_nationkey", "n_regionkey"],
            decimals: &[],
            dates: &[],
            expected_rows: 25,
        },
        TpchTable::Supplier => TableContract {
            fields: &[
                "s_suppkey",
                "s_name",
                "s_address",
                "s_nationkey",
                "s_phone",
                "s_acctbal",
                "s_comment",
            ],
            keys: &["s_suppkey"],
            integers: &["s_suppkey", "s_nationkey"],
            decimals: &["s_acctbal"],
            dates: &[],
            expected_rows: 10,
        },
        TpchTable::Customer => TableContract {
            fields: &[
                "c_custkey",
                "c_name",
                "c_address",
                "c_nationkey",
                "c_phone",
                "c_acctbal",
                "c_mktsegment",
                "c_comment",
            ],
            keys: &["c_custkey"],
            integers: &["c_custkey", "c_nationkey"],
            decimals: &["c_acctbal"],
            dates: &[],
            expected_rows: 150,
        },
        TpchTable::Part => TableContract {
            fields: &[
                "p_partkey",
                "p_name",
                "p_mfgr",
                "p_brand",
                "p_type",
                "p_size",
                "p_container",
                "p_retailprice",
                "p_comment",
            ],
            keys: &["p_partkey"],
            integers: &["p_partkey", "p_size"],
            decimals: &["p_retailprice"],
            dates: &[],
            expected_rows: 200,
        },
        TpchTable::Partsupp => TableContract {
            fields: &[
                "ps_partkey",
                "ps_suppkey",
                "ps_availqty",
                "ps_supplycost",
                "ps_comment",
            ],
            keys: &["ps_partkey", "ps_suppkey"],
            integers: &["ps_partkey", "ps_suppkey", "ps_availqty"],
            decimals: &["ps_supplycost"],
            dates: &[],
            expected_rows: 800,
        },
        TpchTable::Orders => TableContract {
            fields: &[
                "o_orderkey",
                "o_custkey",
                "o_orderstatus",
                "o_totalprice",
                "o_orderdate",
                "o_orderpriority",
                "o_clerk",
                "o_shippriority",
                "o_comment",
            ],
            keys: &["o_orderkey"],
            integers: &["o_orderkey", "o_custkey", "o_shippriority"],
            decimals: &["o_totalprice"],
            dates: &["o_orderdate"],
            expected_rows: 1500,
        },
        TpchTable::Lineitem => TableContract {
            fields: &[
                "l_orderkey",
                "l_partkey",
                "l_suppkey",
                "l_linenumber",
                "l_quantity",
                "l_extendedprice",
                "l_discount",
                "l_tax",
                "l_returnflag",
                "l_linestatus",
                "l_shipdate",
                "l_commitdate",
                "l_receiptdate",
                "l_shipinstruct",
                "l_shipmode",
                "l_comment",
            ],
            keys: &["l_orderkey", "l_linenumber"],
            integers: &["l_orderkey", "l_partkey", "l_suppkey", "l_linenumber"],
            decimals: &["l_quantity", "l_extendedprice", "l_discount", "l_tax"],
            dates: &["l_shipdate", "l_commitdate", "l_receiptdate"],
            expected_rows: 6005,
        },
    }
}

fn aggregate_sql(contract: &TableContract) -> String {
    // CSV's admitted csv-standard-v1 columns are Utf8. Explicit casts establish
    // the same logical comparison while the raw sample below checks that the
    // binary/table readers actually preserve declared decimal and date types.
    let key = contract
        .keys
        .iter()
        .map(|key| format!("CAST({key} AS VARCHAR)"))
        .collect::<Vec<_>>()
        .join(", ':', ");
    let mut expressions = vec![
        "COUNT(*) AS row_count".to_owned(),
        format!("COUNT(DISTINCT CONCAT({key})) AS distinct_keys"),
    ];
    for field in contract.integers {
        for operation in ["MIN", "MAX", "SUM"] {
            expressions.push(format!(
                "{operation}(CAST({field} AS BIGINT)) AS {field}_{operation}"
            ));
        }
    }
    for field in contract.decimals {
        for operation in ["MIN", "MAX", "SUM"] {
            expressions.push(format!(
                "{operation}(CAST({field} AS DECIMAL(15,2))) AS {field}_{operation}"
            ));
        }
    }
    for field in contract.dates {
        for operation in ["MIN", "MAX"] {
            expressions.push(format!(
                "{operation}(CAST({field} AS DATE)) AS {field}_{operation}"
            ));
        }
    }
    format!("SELECT {} FROM data", expressions.join(", "))
}

fn sample_sql(contract: &TableContract) -> String {
    let order = contract
        .keys
        .iter()
        .map(|key| format!("CAST({key} AS BIGINT)"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "SELECT {} FROM data ORDER BY {order} LIMIT 3",
        contract.fields.join(", ")
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires prepared native ORC and Java resources; run both preparation scripts first"]
async fn all_64_generated_targets_reopen_and_query_with_exact_tpch_fidelity() {
    let _gate = OFFLINE_GATE.lock().await;
    roundtrip(
        FormatOptions::default(),
        TpchTable::ALL.to_vec(),
        OutputFormat::ALL.to_vec(),
        true,
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires prepared native ORC and Java resources; run both preparation scripts first"]
async fn advanced_options_across_all_eight_formats_preserve_exact_tpch_rows() {
    let _gate = OFFLINE_GATE.lock().await;
    let mut options = FormatOptions::default();
    options.parquet.row_group_rows = 333;
    options.parquet.page_rows = 64;
    options.parquet.page_kib = 4;
    options.parquet.dictionary = false;
    options.parquet.bloom_columns = BloomColumns::Keys;
    options.parquet.bloom_fpp = 0.001;
    options.orc.compression = OrcCompression::None;
    options.orc.stripe_mib = 1;
    options.orc.buffer_kib = 4;
    options.orc.row_index_stride = 1000;
    options.orc.bloom_columns = BloomColumns::All;
    options.orc.bloom_fpp = 0.001;
    options.avro.codec = AvroCodec::Zstandard;
    options.avro.block_kib = 1;
    options.csv.line_ending = CsvLineEnding::Lf;
    options.csv.quote_style = CsvQuoteStyle::Always;
    options.paimon.bucket_count = 4;
    options.paimon.parquet_buffer_mib = 1;
    options.paimon.target_file_mib = 1;
    options.paimon.compression = PaimonCompression::Lz4;
    options.paimon.metadata_stats = MetadataStats::Counts;
    options.iceberg.data_file_rows = 501;
    options.iceberg.parquet.row_group_rows = 127;
    options.iceberg.parquet.compression = ParquetCompression::Gzip;
    options.iceberg.parquet.statistics = StatisticsLevel::Chunk;
    options.iceberg.parquet.offset_index = false;
    options.iceberg.parquet.bloom_columns = BloomColumns::All;
    options.delta.data_file_rows = 257;
    options.delta.parquet.row_group_rows = 100;
    options.delta.parquet.page_rows = 25;
    options.delta.parquet.page_kib = 4;
    options.delta.parquet.compression = ParquetCompression::Zstd;
    options.delta.parquet.statistics = StatisticsLevel::None;
    options.delta.parquet.offset_index = false;
    options.delta.parquet.dictionary = false;
    options.delta.parquet.bloom_columns = BloomColumns::Keys;
    options.hudi.index_type = HudiIndexType::Bloom;
    options.hudi.compression = ParquetCompression::Snappy;
    options.hudi.row_group_mib = 1;
    options.hudi.page_kib = 4;
    options.hudi.max_file_mib = 2;
    roundtrip(
        options,
        vec![TpchTable::Partsupp, TpchTable::Orders, TpchTable::Lineitem],
        OutputFormat::ALL.to_vec(),
        true,
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires prepared native ORC resources; run scripts/prepare-orc-generator.py first"]
async fn native_orc_without_java_reopens_all_eight_tpch_tables() {
    let _gate = OFFLINE_GATE.lock().await;
    roundtrip(
        FormatOptions::default(),
        TpchTable::ALL.to_vec(),
        vec![OutputFormat::Parquet, OutputFormat::Orc],
        false,
    )
    .await;
}

fn prepared_orc() -> OrcRuntime {
    let writer = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../src-tauri/resources/orc-generator/prisena-orc-writer");
    assert!(
        writer.is_file(),
        "prepare native ORC resources before this explicit gate"
    );
    OrcRuntime { writer }
}

async fn roundtrip(
    format_options: FormatOptions,
    tables: Vec<TpchTable>,
    formats: Vec<OutputFormat>,
    use_java: bool,
) {
    let total_outputs = tables.len() * formats.len();
    let repository = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let resources = repository.join("src-tauri/resources/generator-runtime");
    let java = JavaRuntime {
        java: resources.join("runtime/bin/java"),
        helper_jar: resources.join("generator-writers.jar"),
    };
    assert!(
        !use_java || (java.java.is_file() && java.helper_jar.is_file()),
        "prepare the bundled generator resources before this explicit offline gate"
    );
    let temporary = tempfile::tempdir().unwrap();
    let parent = temporary.path().join("Generator 数据 with spaces");
    fs::create_dir(&parent).unwrap();
    let generator = GeneratorRuntime::new(use_java.then_some(java));
    if formats.contains(&OutputFormat::Orc) {
        generator.configure_orc(prepared_orc());
    }
    // Drop order drains a failed/canceled writer before TempDir can remove its
    // owner tree. Every successful Session is also closed before assertions.
    let _drain = DrainOnDrop(generator.clone());
    let directory = generator.select_directory(OWNER, parent.clone()).unwrap();
    let authorization = generator
        .selected_directory(OWNER, &directory.directory_id)
        .unwrap();
    let started = generator
        .start(
            OWNER,
            GenerationSpec {
                scale_factor: ScaleFactor::Tiny,
                tables: tables.clone(),
                formats,
                format_options: format_options.clone(),
            },
            "tpch-0.001".to_owned(),
            authorization,
        )
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(300);
    let mut last_completed = 0;
    let snapshot = loop {
        let state = generator.state(OWNER).unwrap();
        assert_eq!(state.job_id, started.job_id);
        if state.completed_outputs != last_completed {
            eprintln!(
                "Generator: {}/{total_outputs} outputs, {:?}/{:?}",
                state.completed_outputs, state.current_format, state.current_table
            );
            last_completed = state.completed_outputs;
        }
        if state.phase.is_terminal() && !generator.has_active_generation() {
            break state;
        }
        assert!(Instant::now() < deadline, "generation timed out: {state:?}");
        tokio::time::sleep(Duration::from_millis(250)).await;
    };
    assert_eq!(
        snapshot.phase,
        GenerationPhase::Completed,
        "generation failed: {:?}",
        snapshot.error
    );
    assert_eq!(snapshot.outputs.len(), total_outputs);
    assert_eq!(snapshot.format_options, format_options);
    assert_eq!(snapshot.completed_outputs as usize, total_outputs);
    let published = generator
        .published_directory(OWNER, &snapshot.job_id)
        .unwrap();
    assert!(published.is_dir());
    assert_eq!(
        fs::read_dir(&parent).unwrap().count(),
        1,
        "publication must leave no staging tree"
    );
    let mut outputs = snapshot.outputs;
    outputs.sort_by_key(|output| (output.format, output.table));
    let workbench = Workbench::default();
    let mut baselines = BTreeMap::<TpchTable, (Value, Value)>::new();
    for (index, output) in outputs.iter().enumerate() {
        let label = format!("{}/{}", output.format.as_str(), output.table.as_str());
        let expected = contract(output.table);
        assert_eq!(
            output.row_count, expected.expected_rows,
            "{label}: generated count"
        );
        let overview = open_generated_target(
            &workbench,
            &generator,
            OWNER,
            &snapshot.job_id,
            &output.output_id,
            format!("generator-roundtrip-{index}"),
        )
        .await
        .unwrap_or_else(|error| panic!("{label}: generated target Open failed: {error}"));
        let session = overview.session_id().to_owned();
        let result: Result<(Value, Value), String> = async {
            let aggregate = run_query(&workbench, &session, aggregate_sql(&expected), 1).await?;
            let sample = run_query(&workbench, &session, sample_sql(&expected), 3).await?;
            Ok((
                serde_json::to_value(aggregate).unwrap(),
                serde_json::to_value(sample).unwrap(),
            ))
        }
        .await;
        assert!(
            close_inspection_session(&workbench, &session).await,
            "{label}: release Session"
        );
        let (aggregate, sample) =
            result.unwrap_or_else(|error| panic!("{label}: Query failed: {error}"));
        assert_eq!(aggregate["status"], "completed", "{label}");
        assert_eq!(sample["status"], "completed", "{label}");
        assert_eq!(
            aggregate["rows"][0][0],
            expected.expected_rows.to_string(),
            "{label}: query count"
        );
        // Preserve tpchgen 2.0.2's exact fractional-scale source rows. With
        // only 10 suppliers, its modulo supplier-selection formula yields
        // 700 distinct PARTSUPP pairs across 800 records at SF 0.001 (for
        // example, part 31 selects suppliers 2 and 7 twice each). This is an
        // inspection sample, not a conforming benchmark database. Every
        // format must retain all 800 occurrences and the same aggregates.
        let expected_distinct = if output.table == TpchTable::Partsupp {
            700
        } else {
            expected.expected_rows
        };
        assert_eq!(
            aggregate["rows"][0][1],
            expected_distinct.to_string(),
            "{label}: exact source key cardinality"
        );
        assert_eq!(sample["rows"].as_array().unwrap().len(), 3, "{label}");
        let expected_first_key = if matches!(output.table, TpchTable::Region | TpchTable::Nation) {
            "0"
        } else {
            "1"
        };
        assert_eq!(
            sample["rows"][0][0], expected_first_key,
            "{label}: first key"
        );
        if output.table == TpchTable::Orders {
            assert_eq!(
                sample["rows"][0][4], "1996-01-02",
                "{label}: canonical first date"
            );
        }
        for field in sample["columns"].as_array().unwrap() {
            let name = field["name"].as_str().unwrap();
            let actual_type = field["type"].as_str().unwrap();
            if output.format == OutputFormat::Csv {
                assert_eq!(
                    actual_type, "Utf8",
                    "{label}: CSV retains its established Utf8 contract"
                );
            } else if expected.decimals.contains(&name) {
                assert_eq!(
                    actual_type, "Decimal128(15, 2)",
                    "{label}/{name}: declared decimal type"
                );
            } else if expected.dates.contains(&name) {
                assert_eq!(actual_type, "Date32", "{label}/{name}: declared date type");
            }
        }
        if output.format == OutputFormat::Parquet {
            assert!(
                baselines
                    .insert(
                        output.table,
                        (aggregate["rows"].clone(), sample["rows"].clone())
                    )
                    .is_none()
            );
        } else {
            let (expected_aggregate, expected_sample) = baselines
                .get(&output.table)
                .expect("Parquet baseline is verified first");
            assert_eq!(
                &aggregate["rows"], expected_aggregate,
                "{label}: keys and exact decimal/date aggregates differ from Parquet"
            );
            assert_eq!(
                &sample["rows"], expected_sample,
                "{label}: raw logical sample differs from Parquet"
            );
        }
        eprintln!(
            "PASS {label}: {} rows, primary keys, raw samples, exact decimal/date aggregates",
            expected.expected_rows
        );
    }
    assert_eq!(baselines.len(), tables.len());
    generator.drain_window(OWNER);
    assert!(generator.state(OWNER).is_none());
    assert!(
        published.is_dir(),
        "closing the owner must not delete published user data"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires the prepared bundled Java resources; run scripts/prepare-generator-runtime.py first"]
async fn real_hudi_generation_cancel_drains_before_cleanup() {
    let _gate = OFFLINE_GATE.lock().await;
    cancel_generation(OutputFormat::Hudi).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires prepared native ORC resources; run scripts/prepare-orc-generator.py first"]
async fn native_orc_cancel_without_java_drains_before_cleanup() {
    let _gate = OFFLINE_GATE.lock().await;
    cancel_generation(OutputFormat::Orc).await;
}

async fn cancel_generation(format: OutputFormat) {
    let repository = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let resources = repository.join("src-tauri/resources/generator-runtime");
    let java = JavaRuntime {
        java: resources.join("runtime/bin/java"),
        helper_jar: resources.join("generator-writers.jar"),
    };
    assert!(
        format != OutputFormat::Hudi || (java.java.is_file() && java.helper_jar.is_file()),
        "prepare bundled resources before this explicit offline gate"
    );
    let temporary = tempfile::tempdir().unwrap();
    let parent = temporary.path().join("Cancel 生成 with spaces");
    fs::create_dir(&parent).unwrap();
    let generator = GeneratorRuntime::new((format == OutputFormat::Hudi).then_some(java));
    if format == OutputFormat::Orc {
        generator.configure_orc(prepared_orc());
    }
    let _drain = DrainOnDrop(generator.clone());
    let directory = generator.select_directory(OWNER, parent.clone()).unwrap();
    let authorization = generator
        .selected_directory(OWNER, &directory.directory_id)
        .unwrap();
    let started = generator
        .start(
            OWNER,
            GenerationSpec {
                scale_factor: ScaleFactor::Large,
                tables: vec![TpchTable::Lineitem],
                formats: vec![format],
                format_options: Default::default(),
            },
            "tpch-canceled".to_owned(),
            authorization,
        )
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(120);
    let acknowledged = loop {
        let state = generator.state(OWNER).unwrap();
        assert_eq!(state.job_id, started.job_id);
        assert!(
            !state.phase.is_terminal(),
            "large {format:?} generation ended before cancellation: {state:?}"
        );
        assert!(
            state.outputs.is_empty(),
            "unpublished outputs must not be offered"
        );
        if state.rows_written >= 8192 {
            break state.rows_written;
        }
        assert!(
            Instant::now() < deadline,
            "helper never acknowledged a complete batch: {state:?}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    let canceled = generator.cancel(OWNER, &started.job_id).unwrap();
    assert_eq!(canceled.phase, GenerationPhase::Canceling);
    assert!(canceled.outputs.is_empty());
    let drain_deadline = Instant::now() + Duration::from_secs(30);
    let settled = loop {
        let state = generator.state(OWNER).unwrap();
        if state.phase.is_terminal() && !generator.has_active_generation() {
            break state;
        }
        assert!(
            Instant::now() < drain_deadline,
            "{format:?} generation did not drain after accepted cancellation: {state:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    };
    assert_eq!(
        settled.phase,
        GenerationPhase::Canceled,
        "{:?}",
        settled.error
    );
    assert_eq!(settled.completed_outputs, 0);
    assert!(settled.outputs.is_empty());
    assert!(!parent.join("tpch-canceled").exists());
    assert_eq!(
        fs::read_dir(&parent).unwrap().count(),
        0,
        "all owned staging and writer temporary output must be gone after drain"
    );
    eprintln!(
        "PASS: real {format:?} SF1 canceled after {acknowledged} acknowledged rows, child drained, no published or partial output"
    );
}
