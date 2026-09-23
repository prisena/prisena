//! Create-only wide Parquet fixture for the plugin native performance matrix.
//!
//! Usage: cargo run --locked -p prisena-parquet --example generate_plugin_perf_fixture -- /absolute/output.parquet
//! The parent directory must exist. Existing output is never replaced.

use std::error::Error;
use std::fs::{File, hard_link, remove_file};
use std::path::PathBuf;
use std::sync::Arc;

use datafusion::arrow::array::{ArrayRef, Int32Array, Int64Array};
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::parquet::arrow::ArrowWriter;
use datafusion::parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use datafusion::parquet::basic::Compression;
use datafusion::parquet::file::properties::{EnabledStatistics, WriterProperties};
use datafusion::prelude::{ParquetReadOptions, SessionContext};

const ROW_GROUPS: usize = 96;
const COLUMNS: usize = 128;
const ROWS_PER_GROUP: usize = 1_000;
const PAGE_ROWS: usize = 128;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let output = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("output path is required")?,
    );
    let parent = output
        .parent()
        .ok_or("output has no parent")?
        .canonicalize()?;
    let output = parent.join(output.file_name().ok_or("output has no file name")?);
    if output.exists() {
        return Err("output already exists".into());
    }
    let temporary = output.with_extension(format!("tmp-{}.parquet", std::process::id()));
    let result = async {
        create_fixture(&temporary)?;
        let context = SessionContext::new();
        context
            .register_parquet(
                "data",
                temporary.to_str().ok_or("temporary path is not UTF-8")?,
                ParquetReadOptions::default(),
            )
            .await?;
        let direct = context
            .sql("SELECT COUNT(*) AS n, SUM(c000) AS total FROM data")
            .await?
            .collect()
            .await?;
        if direct.first().is_none_or(|batch| batch.num_rows() != 1) {
            return Err("DataFusion did not read one aggregate row".into());
        }
        let count = direct[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .ok_or("DataFusion returned a non-integer row count")?
            .value(0);
        if count != (ROW_GROUPS * ROWS_PER_GROUP) as i64 {
            return Err("DataFusion read an incomplete fixture".into());
        }
        let total = direct[0]
            .column(1)
            .as_any()
            .downcast_ref::<Int64Array>()
            .ok_or("DataFusion returned a non-integer sum")?
            .value(0);
        let expected_total = 31_i64 * (count - 1) * count / 2;
        if total != expected_total {
            return Err("DataFusion read incorrect fixture values".into());
        }
        Ok::<_, Box<dyn Error>>(())
    }
    .await;
    if result.is_err() {
        let _ = remove_file(&temporary);
    }
    result?;
    // A hard link publishes only if the requested name is still absent.
    let published = hard_link(&temporary, &output);
    let _ = remove_file(&temporary);
    published?;

    let reader = ParquetRecordBatchReaderBuilder::try_new(File::open(&output)?)?;
    let metadata = reader.metadata();
    assert_eq!(metadata.num_row_groups(), ROW_GROUPS);
    assert_eq!(
        metadata.file_metadata().num_rows(),
        (ROW_GROUPS * ROWS_PER_GROUP) as i64
    );
    assert_eq!(
        metadata.file_metadata().schema_descr().num_columns(),
        COLUMNS
    );
    println!(
        "{}",
        serde_json::json!({
            "path": output,
            "bytes": output.metadata()?.len(),
            "rows": metadata.file_metadata().num_rows(),
            "rowGroups": metadata.num_row_groups(),
            "leafColumns": metadata.file_metadata().schema_descr().num_columns(),
            "columnChunks": ROW_GROUPS * COLUMNS,
        "pageRows": PAGE_ROWS,
        "directQueryRows": ROW_GROUPS * ROWS_PER_GROUP,
        })
    );
    Ok(())
}

fn create_fixture(path: &PathBuf) -> Result<(), Box<dyn Error>> {
    let schema = Arc::new(Schema::new(
        (0..COLUMNS)
            .map(|column| Field::new(format!("c{column:03}"), DataType::Int32, false))
            .collect::<Vec<_>>(),
    ));
    let properties = WriterProperties::builder()
        .set_created_by("prisena plugin acceptance fixture".into())
        .set_compression(Compression::ZSTD(Default::default()))
        .set_dictionary_enabled(false)
        .set_statistics_enabled(EnabledStatistics::Page)
        .set_offset_index_disabled(false)
        .set_data_page_row_count_limit(PAGE_ROWS)
        .set_write_batch_size(PAGE_ROWS)
        .set_max_row_group_row_count(Some(ROWS_PER_GROUP))
        .build();
    let mut writer = ArrowWriter::try_new(
        File::create_new(path)?,
        Arc::clone(&schema),
        Some(properties),
    )?;
    for group in 0..ROW_GROUPS {
        let arrays = (0..COLUMNS)
            .map(|column| {
                let values = (0..ROWS_PER_GROUP).map(|row| {
                    ((group * ROWS_PER_GROUP + row) as i32)
                        .wrapping_mul(31)
                        .wrapping_add(column as i32)
                });
                Arc::new(Int32Array::from_iter_values(values)) as ArrayRef
            })
            .collect::<Vec<_>>();
        writer.write(&RecordBatch::try_new(Arc::clone(&schema), arrays)?)?;
        writer.flush()?;
    }
    writer.close()?;
    Ok(())
}
