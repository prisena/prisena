//! New-file-only medium scan fixture. No dependency beyond the pinned worker graph.
use std::fs::OpenOptions;
use std::sync::Arc;

use datafusion::arrow::array::{Int32Array, UInt64Array};
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::parquet::arrow::ArrowWriter;
use datafusion::parquet::basic::{Compression, Encoding};
use datafusion::parquet::file::properties::WriterProperties;
use format_worker_protocol::Result;
use serde_json::json;

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let path = args
        .next()
        .ok_or("usage: generate_scan_fixture NEW_OUTPUT [ROWS]")?;
    let rows = args
        .next()
        .map(|v| v.to_string_lossy().parse::<u64>())
        .transpose()?
        .unwrap_or(8_000_000);
    let multi_gb = match args.next().as_deref().and_then(|v| v.to_str()) {
        None => false,
        Some("--multi-gb") => true,
        _ => return Err("unknown fixture experiment option".into()),
    };
    if rows == 0 || rows > if multi_gb { 300_000_000 } else { 8_000_000 } || args.next().is_some() {
        return Err("rows exceed the selected finite fixture bound".into());
    }
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    let schema = Arc::new(Schema::new(vec![
        Field::new("vendor_id", DataType::Int32, false),
        Field::new("trip_id", DataType::UInt64, false),
    ]));
    let properties = WriterProperties::builder()
        .set_compression(Compression::UNCOMPRESSED)
        .set_dictionary_enabled(false)
        .set_encoding(Encoding::PLAIN)
        .set_max_row_group_row_count(Some(65_536))
        .set_data_page_size_limit(64 * 1024)
        .build();
    let mut writer = ArrowWriter::try_new(file, Arc::clone(&schema), Some(properties))?;
    let mut counts = [0u64; 3];
    let mut sums = [0u64; 3];
    let mut random = 0x71f0_539a_a53c_09d7_u64;
    for start in (0..rows).step_by(65_536) {
        let end = (start + 65_536).min(rows);
        let mut vendors = Vec::with_capacity((end - start) as usize);
        let mut trips = Vec::with_capacity((end - start) as usize);
        for row in start..end {
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            let trip = random % 1_000_000_000;
            let vendor = (row % 3) as usize;
            vendors.push(vendor as i32 + 1);
            trips.push(trip);
            counts[vendor] += 1;
            sums[vendor] += trip;
        }
        writer.write(&RecordBatch::try_new(
            Arc::clone(&schema),
            vec![
                Arc::new(Int32Array::from(vendors)),
                Arc::new(UInt64Array::from(trips)),
            ],
        )?)?;
    }
    writer.close()?;
    let expected: Vec<_> = (0..3)
        .filter(|&i| counts[i] > 0)
        .map(|i| {
            vec![
                (i + 1).to_string(),
                counts[i].to_string(),
                sums[i].to_string(),
            ]
        })
        .collect();
    println!(
        "{}",
        json!({"rows":rows,"bytes":std::fs::metadata(path)?.len(),"aggregateRows":expected})
    );
    Ok(())
}
