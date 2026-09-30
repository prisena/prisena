//! Reproducible local fixture for Prisena inspection and query checks.
//!
//! This writes `test-data/prisena-demo.parquet`, the tracked fixture the
//! Workbench checks open against. It lives beside the Parquet leaf because the
//! host is engine-free after the Application Worker Cutover; nothing in the
//! host or the Worker links this example.

use std::collections::HashMap;
use std::error::Error;
use std::fs::File;
use std::path::PathBuf;
use std::sync::Arc;

use datafusion::arrow::array::{
    ArrayRef, BooleanArray, Decimal128Array, Float64Array, Int16Array, Int32Array, ListBuilder,
    StringArray, StringBuilder, StructArray, TimestampMicrosecondArray, UInt64Array,
};
use datafusion::arrow::buffer::NullBuffer;
use datafusion::arrow::datatypes::{DataType, Field, Fields, Schema, TimeUnit};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::arrow::util::pretty::pretty_format_batches;
use datafusion::parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use datafusion::parquet::arrow::{ArrowWriter, PARQUET_FIELD_ID_META_KEY};
use datafusion::parquet::basic::Compression;
use datafusion::parquet::file::metadata::{KeyValue, SortingColumn};
use datafusion::parquet::file::properties::{EnabledStatistics, WriterProperties, WriterVersion};
use datafusion::prelude::{ParquetReadOptions, SessionContext};

const ROW_GROUPS: usize = 12;
const ROWS_PER_GROUP: usize = 500;
const BASE_TIMESTAMP_MICROS: i64 = 1_735_689_600_000_000; // 2025-01-01T00:00:00Z

const SMOKE_SQL: &str = r#"
SELECT
  pickup_location.borough AS borough,
  date_trunc('day', pickup_at) AS pickup_day,
  count(*) AS trips,
  round(avg(trip_distance), 2) AS avg_distance,
  round(approx_percentile_cont(fare_amount, 0.95), 2) AS fare_p95
FROM data
WHERE pickup_at >= timestamp '2025-01-01'
  AND pickup_at < timestamp '2025-02-01'
GROUP BY 1, 2
ORDER BY trips DESC
LIMIT 10
"#;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let output = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/prisena-demo.parquet")
        });
    let output = output.canonicalize().or_else(|_| {
        let parent = output.parent().ok_or("output has no parent directory")?;
        std::fs::create_dir_all(parent)?;
        Ok::<PathBuf, Box<dyn Error>>(
            parent
                .canonicalize()?
                .join(output.file_name().ok_or("output has no file name")?),
        )
    })?;
    let temporary = output.with_extension("parquet.tmp");

    let payment_fields = Fields::from(vec![
        Arc::new(field("type", DataType::Utf8, false, 81)),
        Arc::new(field("tip_amount", DataType::Decimal128(10, 2), true, 82)),
    ]);
    let location_fields = Fields::from(vec![
        Arc::new(field("zone_id", DataType::Int16, false, 91)),
        Arc::new(field("borough", DataType::Utf8, true, 92)),
    ]);
    let route_item = Arc::new(field("element", DataType::Utf8, true, 101));

    let mut schema_metadata = HashMap::new();
    schema_metadata.insert(
        "fixture.purpose".to_string(),
        "Prisena local demo".to_string(),
    );
    schema_metadata.insert("fixture.version".to_string(), "1".to_string());
    schema_metadata.insert("fixture.default_table".to_string(), "data".to_string());

    let schema = Arc::new(Schema::new_with_metadata(
        vec![
            field("vendor_id", DataType::Int32, false, 1),
            field(
                "pickup_at",
                DataType::Timestamp(TimeUnit::Microsecond, Some("UTC".into())),
                false,
                2,
            ),
            field(
                "dropoff_at",
                DataType::Timestamp(TimeUnit::Microsecond, Some("UTC".into())),
                true,
                3,
            ),
            field("passenger_count", DataType::Int16, true, 4),
            field("trip_distance", DataType::Float64, false, 5),
            field("fare_amount", DataType::Float64, false, 6),
            field("fare_decimal", DataType::Decimal128(12, 2), true, 7),
            field("payment", DataType::Struct(payment_fields.clone()), true, 8),
            field(
                "pickup_location",
                DataType::Struct(location_fields.clone()),
                false,
                9,
            ),
            field(
                "route_segments",
                DataType::List(Arc::clone(&route_item)),
                true,
                10,
            ),
            field("trip_id", DataType::UInt64, false, 11),
            field("is_airport", DataType::Boolean, false, 12),
            field("note", DataType::Utf8, true, 13),
        ],
        schema_metadata,
    ));

    let properties = WriterProperties::builder()
        .set_writer_version(WriterVersion::PARQUET_2_0)
        .set_created_by("prisena demo generator".to_string())
        .set_compression(Compression::ZSTD(Default::default()))
        .set_dictionary_enabled(true)
        .set_statistics_enabled(EnabledStatistics::Page)
        .set_offset_index_disabled(false)
        .set_data_page_row_count_limit(128)
        .set_data_page_size_limit(8 * 1024)
        .set_write_batch_size(64)
        .set_max_row_group_row_count(Some(ROWS_PER_GROUP))
        .set_bloom_filter_enabled(true)
        .set_bloom_filter_fpp(0.01)
        .set_bloom_filter_max_ndv(10_000)
        .set_sorting_columns(Some(vec![SortingColumn {
            column_idx: 1,
            descending: false,
            nulls_first: false,
        }]))
        .set_key_value_metadata(Some(vec![
            KeyValue::new("fixture.name".to_string(), "prisena-demo".to_string()),
            KeyValue::new(
                "fixture.rows".to_string(),
                (ROW_GROUPS * ROWS_PER_GROUP).to_string(),
            ),
            KeyValue::new("fixture.row_groups".to_string(), ROW_GROUPS.to_string()),
        ]))
        .build();

    let file = File::create(&temporary)?;
    let mut writer = ArrowWriter::try_new(file, Arc::clone(&schema), Some(properties))?;
    for row_group in 0..ROW_GROUPS {
        writer.write(&make_batch(
            Arc::clone(&schema),
            payment_fields.clone(),
            location_fields.clone(),
            Arc::clone(&route_item),
            row_group,
        )?)?;
    }
    writer.close()?;
    std::fs::rename(&temporary, &output)?;

    let reader = ParquetRecordBatchReaderBuilder::try_new(File::open(&output)?)?;
    let metadata = reader.metadata();
    let leaf_columns = metadata.file_metadata().schema_descr().num_columns();
    let chunks = metadata
        .row_groups()
        .iter()
        .flat_map(|group| group.columns());
    let (mut column_indexes, mut offset_indexes, mut bloom_filters) = (0, 0, 0);
    for chunk in chunks {
        column_indexes += usize::from(chunk.column_index_offset().is_some());
        offset_indexes += usize::from(chunk.offset_index_offset().is_some());
        bloom_filters += usize::from(chunk.bloom_filter_offset().is_some());
    }

    let context = SessionContext::new();
    context
        .register_parquet(
            "data",
            output.to_str().ok_or("output path is not UTF-8")?,
            ParquetReadOptions::default(),
        )
        .await?;
    let result = context.sql(SMOKE_SQL).await?.collect().await?;

    println!("Created: {}", output.display());
    println!("Size: {} bytes", output.metadata()?.len());
    println!(
        "Structure: {} rows, {} row groups, {} leaf columns",
        metadata.file_metadata().num_rows(),
        metadata.num_row_groups(),
        leaf_columns
    );
    println!("Indexes: {column_indexes} column, {offset_indexes} offset, {bloom_filters} bloom");
    println!(
        "\nDefault SQL smoke result:\n{}",
        pretty_format_batches(&result)?
    );

    Ok(())
}

fn field(name: &str, data_type: DataType, nullable: bool, field_id: i32) -> Field {
    let mut metadata = HashMap::new();
    metadata.insert(PARQUET_FIELD_ID_META_KEY.to_string(), field_id.to_string());
    Field::new(name, data_type, nullable).with_metadata(metadata)
}

fn make_batch(
    schema: Arc<Schema>,
    payment_fields: Fields,
    location_fields: Fields,
    route_item: Arc<Field>,
    row_group: usize,
) -> Result<RecordBatch, Box<dyn Error>> {
    let first_row = row_group * ROWS_PER_GROUP;
    let mut vendor_ids = Vec::with_capacity(ROWS_PER_GROUP);
    let mut pickup_times = Vec::with_capacity(ROWS_PER_GROUP);
    let mut dropoff_times = Vec::with_capacity(ROWS_PER_GROUP);
    let mut passenger_counts = Vec::with_capacity(ROWS_PER_GROUP);
    let mut distances = Vec::with_capacity(ROWS_PER_GROUP);
    let mut fare_amounts = Vec::with_capacity(ROWS_PER_GROUP);
    let mut fare_decimals = Vec::with_capacity(ROWS_PER_GROUP);
    let mut payment_types = Vec::with_capacity(ROWS_PER_GROUP);
    let mut tip_amounts = Vec::with_capacity(ROWS_PER_GROUP);
    let mut payment_validity = Vec::with_capacity(ROWS_PER_GROUP);
    let mut zone_ids = Vec::with_capacity(ROWS_PER_GROUP);
    let mut boroughs = Vec::with_capacity(ROWS_PER_GROUP);
    let mut trip_ids = Vec::with_capacity(ROWS_PER_GROUP);
    let mut airport_flags = Vec::with_capacity(ROWS_PER_GROUP);
    let mut notes = Vec::with_capacity(ROWS_PER_GROUP);
    let mut routes = ListBuilder::new(StringBuilder::new()).with_field(route_item);

    let borough_names = ["Manhattan", "Queens", "Brooklyn", "Bronx", "Staten Island"];
    let payment_names = ["card", "cash", "wallet", "corporate"];
    let route_names = ["local", "bridge", "tunnel", "express", "airport"];

    for local_row in 0..ROWS_PER_GROUP {
        let row = first_row + local_row;
        let pickup = BASE_TIMESTAMP_MICROS + row as i64 * 60_000_000;
        let minutes = 8 + (row % 43) as i64;
        let distance = 0.4 + ((row * 37) % 900) as f64 / 10.0;
        let passengers = 1 + (row % 5) as i16;
        let fare = 3.5 + distance * 2.15 + passengers as f64 * 0.8;
        let borough_index = (row / 7 + row_group) % borough_names.len();
        let payment_index = row % payment_names.len();
        let payment_valid = !row.is_multiple_of(23);

        vendor_ids.push(1 + (row % 3) as i32);
        pickup_times.push(pickup);
        dropoff_times.push((!row.is_multiple_of(17)).then_some(pickup + minutes * 60_000_000));
        passenger_counts.push((!row.is_multiple_of(19)).then_some(passengers));
        distances.push(distance);
        fare_amounts.push(fare);
        fare_decimals.push((!row.is_multiple_of(31)).then_some((fare * 100.0).round() as i128));
        payment_types.push(Some(payment_names[payment_index].to_string()));
        tip_amounts.push(
            (payment_valid && payment_names[payment_index] != "cash")
                .then_some(((fare * 0.18) * 100.0).round() as i128),
        );
        payment_validity.push(payment_valid);
        zone_ids.push(1 + ((row * 13) % 263) as i16);
        boroughs.push(Some(borough_names[borough_index].to_string()));
        trip_ids.push(10_000_000_u64 + row as u64);
        airport_flags.push(row.is_multiple_of(11));
        notes.push(match row % 29 {
            0 => None,
            1 => Some("manual review: distance outlier".to_string()),
            2 => Some("driver note: toll included".to_string()),
            _ => Some("normal trip".to_string()),
        });

        if row.is_multiple_of(37) {
            routes.append(false);
        } else {
            let segment_count = 1 + row % 4;
            for segment in 0..segment_count {
                routes
                    .values()
                    .append_value(route_names[(row + segment) % route_names.len()]);
            }
            routes.append(true);
        }
    }

    let payment_type: ArrayRef = Arc::new(StringArray::from(payment_types));
    let tip_amount: ArrayRef =
        Arc::new(Decimal128Array::from(tip_amounts).with_precision_and_scale(10, 2)?);
    let payment: ArrayRef = Arc::new(StructArray::new(
        payment_fields,
        vec![payment_type, tip_amount],
        Some(NullBuffer::from(payment_validity)),
    ));
    let location: ArrayRef = Arc::new(StructArray::new(
        location_fields,
        vec![
            Arc::new(Int16Array::from(zone_ids)),
            Arc::new(StringArray::from(boroughs)),
        ],
        None,
    ));

    Ok(RecordBatch::try_new(
        schema,
        vec![
            Arc::new(Int32Array::from(vendor_ids)),
            Arc::new(TimestampMicrosecondArray::from(pickup_times).with_timezone("UTC")),
            Arc::new(TimestampMicrosecondArray::from(dropoff_times).with_timezone("UTC")),
            Arc::new(Int16Array::from(passenger_counts)),
            Arc::new(Float64Array::from(distances)),
            Arc::new(Float64Array::from(fare_amounts)),
            Arc::new(Decimal128Array::from(fare_decimals).with_precision_and_scale(12, 2)?),
            payment,
            location,
            Arc::new(routes.finish()),
            Arc::new(UInt64Array::from(trip_ids)),
            Arc::new(BooleanArray::from(airport_flags)),
            Arc::new(StringArray::from(notes)),
        ],
    )?)
}
