use arrow_array::{Array, Decimal128Array};
use arrow_schema::DataType;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use prisena_generator::{
    FormatOptions, GenerationError, GenerationObserver, GenerationSpec, OutputFormat, ScaleFactor,
    TpchTable, WriterProgress, generate,
};
use std::{
    fs,
    fs::File,
    path::{Path, PathBuf},
};

struct Observer;
impl GenerationObserver for Observer {
    fn checkpoint(&self) -> Result<(), GenerationError> {
        Ok(())
    }
    fn update(&self, _: WriterProgress) {}
}
fn parquet_files(path: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(path).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            parquet_files(&path, out);
        } else if path
            .extension()
            .is_some_and(|extension| extension == "parquet")
        {
            out.push(path);
        }
    }
}

#[test]
fn six_native_formats_publish_all_eight_tables_with_exact_counts_and_types() {
    let temp = tempfile::tempdir().unwrap();
    let stage = temp.path().join(".stage");
    let published = temp.path().join("TPC-H generated");
    fs::create_dir(&stage).unwrap();
    let formats = vec![
        OutputFormat::Parquet,
        OutputFormat::Csv,
        OutputFormat::Avro,
        OutputFormat::Paimon,
        OutputFormat::Iceberg,
        OutputFormat::Delta,
    ];
    let spec = GenerationSpec {
        scale_factor: ScaleFactor::Tiny,
        tables: TpchTable::ALL.to_vec(),
        formats,
        format_options: Default::default(),
    };
    let outputs = generate(&spec, &stage, &published, &Observer).unwrap();
    assert_eq!(outputs.len(), 48);
    fs::rename(&stage, &published).unwrap();
    for output in outputs {
        let expected = match output.table {
            TpchTable::Region => 5,
            TpchTable::Nation => 25,
            TpchTable::Supplier => 10,
            TpchTable::Customer => 150,
            TpchTable::Part => 200,
            TpchTable::Partsupp => 800,
            TpchTable::Orders => 1500,
            TpchTable::Lineitem => 6005,
        };
        assert_eq!(
            output.row_count, expected,
            "{:?} {:?}",
            output.format, output.table
        );
        assert!(output.byte_count > 0);
        let path = published.join(&output.relative_path);
        assert!(published.join(&output.open_relative_path).is_file() || path.is_dir());
        match output.format {
            OutputFormat::Csv => {
                let mut reader = csv::Reader::from_path(path).unwrap();
                let mut count = 0;
                for row in reader.records() {
                    let row = row.unwrap();
                    if output.table == TpchTable::Orders && count == 0 {
                        assert_eq!(&row[0], "1");
                        assert_eq!(&row[4], "1996-01-02");
                        assert!(row[3].contains('.'));
                    }
                    count += 1;
                }
                assert_eq!(count, expected);
            }
            OutputFormat::Avro => {
                let mut reader = apache_avro::Reader::new(File::open(path).unwrap()).unwrap();
                let first = reader.next().unwrap().unwrap();
                if output.table == TpchTable::Orders {
                    let apache_avro::types::Value::Record(fields) = first else {
                        panic!("expected a record")
                    };
                    assert!(matches!(fields[3].1, apache_avro::types::Value::Decimal(_)));
                    assert!(matches!(fields[4].1, apache_avro::types::Value::Date(_)));
                }
                assert_eq!(reader.map(Result::unwrap).count() as u64 + 1, expected);
            }
            _ => {
                let mut files = Vec::new();
                if output.format == OutputFormat::Parquet {
                    files.push(path.clone());
                } else {
                    parquet_files(&path, &mut files);
                }
                assert!(!files.is_empty());
                let mut count = 0;
                for file in files {
                    let reader =
                        ParquetRecordBatchReaderBuilder::try_new(File::open(file).unwrap())
                            .unwrap()
                            .build()
                            .unwrap();
                    for batch in reader {
                        let batch = batch.unwrap();
                        count += batch.num_rows() as u64;
                        if output.table == TpchTable::Orders {
                            assert_eq!(
                                batch
                                    .schema()
                                    .field_with_name("o_orderdate")
                                    .unwrap()
                                    .data_type(),
                                &DataType::Date32
                            );
                            let prices = batch
                                .column_by_name("o_totalprice")
                                .unwrap()
                                .as_any()
                                .downcast_ref::<Decimal128Array>()
                                .unwrap();
                            assert_eq!(prices.scale(), 2);
                            assert_eq!(prices.precision(), 15);
                            assert_eq!(prices.null_count(), 0);
                        }
                    }
                }
                assert_eq!(count, expected, "{:?} {:?}", output.format, output.table);
                match output.format {
                    OutputFormat::Paimon => {
                        let _: paimon::spec::TableSchema = serde_json::from_slice(
                            &fs::read(path.join("schema/schema-0")).unwrap(),
                        )
                        .unwrap();
                        let snapshot: serde_json::Value = serde_json::from_slice(
                            &fs::read(path.join("snapshot/snapshot-1")).unwrap(),
                        )
                        .unwrap();
                        assert_eq!(snapshot["totalRecordCount"].as_u64(), Some(expected));
                    }
                    OutputFormat::Delta => {
                        assert!(path.join("_delta_log/00000000000000000000.json").is_file());
                        let actions =
                            fs::read_to_string(path.join("_delta_log/00000000000000000001.json"))
                                .unwrap();
                        assert!(actions.lines().any(|line| {
                            serde_json::from_str::<serde_json::Value>(line)
                                .unwrap()
                                .get("add")
                                .is_some()
                        }));
                    }
                    OutputFormat::Iceberg => {
                        let metadata: iceberg::spec::TableMetadata = serde_json::from_slice(
                            &fs::read(published.join(&output.open_relative_path)).unwrap(),
                        )
                        .unwrap();
                        assert!(metadata.current_snapshot().is_some());
                        let snapshot = metadata.current_snapshot().unwrap();
                        let list = url::Url::parse(snapshot.manifest_list())
                            .unwrap()
                            .to_file_path()
                            .unwrap();
                        assert!(
                            list.is_file(),
                            "metadata must refer to the published location"
                        );
                        assert_eq!(
                            snapshot.summary().additional_properties["total-records"],
                            expected.to_string()
                        );
                    }
                    _ => {}
                }
            }
        }
    }
}

#[test]
fn removed_generator_formats_are_rejected_at_the_rust_wire_boundary() {
    for format in ["orc", "hudi"] {
        assert!(
            serde_json::from_value::<GenerationSpec>(serde_json::json!({
                "scaleFactor": "0.001",
                "tables": ["region"],
                "formats": [format],
                "formatOptions": FormatOptions::default(),
            }))
            .is_err()
        );
    }
}
