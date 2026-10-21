//! Compatibility evidence for a fixed, self-produced fixture only.
//!
//! The published reader is not admitted for untrusted application input: see
//! README.md for allocation, arithmetic and cancellation gaps.

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use arrow_array::{Array, Int64Array, RecordBatch, StringArray};
    use arrow_schema::{DataType, Field, Schema};
    use bytes::Bytes;
    use orc_rust::ArrowReaderBuilder;
    use orc_rust::arrow_writer::ArrowWriterBuilder;

    const MAX_FIXTURE_BYTES: usize = 16 * 1024;
    const MAX_ROWS: usize = 4;

    fn fixture_batch() -> RecordBatch {
        let schema = Arc::new(Schema::new(vec![
            Field::new("id", DataType::Int64, false),
            Field::new("label", DataType::Utf8, true),
        ]));
        RecordBatch::try_new(
            schema,
            vec![
                Arc::new(Int64Array::from(vec![1, 2, 3, 4])),
                Arc::new(StringArray::from(vec![
                    Some("alpha"),
                    None,
                    Some("猫"),
                    Some(""),
                ])),
            ],
        )
        .expect("fixed fixture schema")
    }

    fn fixture_bytes() -> Vec<u8> {
        let batch = fixture_batch();
        let mut output = Vec::new();
        let mut writer = ArrowWriterBuilder::new(&mut output, batch.schema())
            .with_batch_size(2)
            .try_build()
            .expect("fixed fixture writer");
        writer.write(&batch.slice(0, 2)).expect("first stripe");
        writer.flush_stripe().expect("first stripe flush");
        writer.write(&batch.slice(2, 2)).expect("second stripe");
        writer.close().expect("fixed fixture footer");
        assert!(output.len() < MAX_FIXTURE_BYTES);
        output
    }

    fn decoded_fixture() -> Vec<RecordBatch> {
        // Only these fixed, self-produced bytes enter the dependency. This
        // source-size bound is not a decoded allocation or parser-safety bound.
        let bytes = fixture_bytes();
        let builder = ArrowReaderBuilder::try_new(Bytes::from(bytes)).expect("fixed ORC metadata");
        assert_eq!(builder.file_metadata().number_of_rows(), MAX_ROWS as u64);
        assert_eq!(builder.file_metadata().stripe_metadatas().len(), 2);
        let batches = builder
            .with_batch_size(2)
            .build()
            .collect::<Result<Vec<_>, _>>()
            .expect("fixed ORC rows");
        assert_eq!(
            batches.iter().map(RecordBatch::num_rows).sum::<usize>(),
            MAX_ROWS
        );
        assert!(batches.iter().all(|batch| batch.num_rows() <= 2));
        batches
    }

    #[test]
    fn deterministic_two_stripe_roundtrip_uses_arrow_59() {
        assert_eq!(fixture_bytes(), fixture_bytes());
        let batches = decoded_fixture();
        let ids = batches
            .iter()
            .flat_map(|batch| {
                batch
                    .column(0)
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .expect("Arrow 59 Int64")
                    .values()
                    .iter()
                    .copied()
            })
            .collect::<Vec<_>>();
        assert_eq!(ids, [1, 2, 3, 4]);
        let labels = batches
            .iter()
            .flat_map(|batch| {
                let array = batch
                    .column(1)
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .expect("Arrow 59 Utf8");
                (0..array.len())
                    .map(|index| (!array.is_null(index)).then(|| array.value(index).to_owned()))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        assert_eq!(
            labels,
            [
                Some("alpha".into()),
                None,
                Some("猫".into()),
                Some("".into())
            ]
        );
    }

    #[test]
    fn empty_file_returns_an_error() {
        assert!(ArrowReaderBuilder::try_new(Bytes::new()).is_err());
    }

    #[test]
    fn truncated_fixture_postscript_returns_an_error() {
        let mut bytes = fixture_bytes();
        bytes.truncate(3);
        assert!(ArrowReaderBuilder::try_new(Bytes::from(bytes)).is_err());
    }

    #[cfg(feature = "query")]
    #[tokio::test]
    async fn decoded_arrow_59_batches_execute_in_datafusion_55() {
        use datafusion::datasource::MemTable;
        use datafusion::prelude::SessionContext;

        let batches = decoded_fixture();
        let table =
            MemTable::try_new(batches[0].schema(), vec![batches]).expect("Arrow cohort matches");
        let context = SessionContext::new();
        context
            .register_table("source", Arc::new(table))
            .expect("fixed table");
        let result = context
            .sql("SELECT COUNT(*) AS rows, SUM(id) AS id_sum, COUNT(label) AS labels FROM source")
            .await
            .expect("fixed SQL")
            .collect()
            .await
            .expect("fixed result");
        assert_eq!(result.len(), 1);
        let batch = &result[0];
        assert_eq!(batch.num_rows(), 1);
        for (index, expected) in [4, 10, 3].into_iter().enumerate() {
            assert_eq!(
                batch
                    .column(index)
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .expect("Int64 aggregate")
                    .value(0),
                expected
            );
        }
    }
}
