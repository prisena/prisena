use super::{Context, error};
use crate::{
    AvroCodec, GenerationError,
    dataset::{self, Kind, Value as Cell},
};
use apache_avro::{Codec, Schema, Writer, types::Value};
use serde_json::json;
use std::{fs::File, path::Path};

pub(crate) fn write(context: &Context<'_>, path: &Path) -> Result<u64, GenerationError> {
    let columns = dataset::columns(context.table);
    let fields:Vec<_>=columns.iter().map(|column| json!({"name":column.name,"type": match column.kind {
        Kind::Long=>json!("long"),Kind::Int=>json!("int"),Kind::String=>json!("string"),
        Kind::Date=>json!({"type":"int","logicalType":"date"}),
        Kind::Decimal=>json!({"type":"bytes","logicalType":"decimal","precision":15,"scale":2}),
    }})).collect();
    let schema=Schema::parse(&json!({"type":"record","name":context.table.as_str(),"namespace":"prisena.tpch","fields":fields})).map_err(error)?;
    let file = File::options()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(error)?;
    let options = &context.format_options.avro;
    let codec = match options.codec {
        AvroCodec::Null => Codec::Null,
        AvroCodec::Deflate => Codec::Deflate(Default::default()),
        AvroCodec::Snappy => Codec::Snappy,
        AvroCodec::Zstandard => Codec::Zstandard(Default::default()),
    };
    let mut writer = Writer::builder()
        .schema(&schema)
        .writer(file)
        .codec(codec)
        .block_size(options.block_kib as usize * 1024)
        .build();
    let mut count = 0_u64;
    for row in dataset::rows(context.table, context.scale) {
        if count.is_multiple_of(dataset::BATCH_ROWS as u64) {
            context.checkpoint()?;
            context.progress(count);
        }
        let values = columns
            .iter()
            .zip(row)
            .map(|(column, cell)| {
                (
                    column.name.to_owned(),
                    match cell {
                        Cell::Long(v) => Value::Long(v),
                        Cell::Int(v) => Value::Int(v),
                        Cell::String(v) => Value::String(v),
                        Cell::Date(v) => Value::Date(v),
                        Cell::Decimal(v) => {
                            Value::Decimal(apache_avro::Decimal::from(v.to_be_bytes().to_vec()))
                        }
                    },
                )
            })
            .collect();
        writer.append(Value::Record(values)).map_err(error)?;
        count += 1;
    }
    writer.flush().map_err(error)?;
    context.progress(count);
    Ok(count)
}
