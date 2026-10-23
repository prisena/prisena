//! Trusted test consumer for pinned, NEW null-repacked cached canonical inputs.
//! No official parser, source access, or generic Iceberg admission is granted.
use arrow_array::{
    Array, BinaryArray, Int32Array, Int64Array, ListArray, RecordBatch, StringArray, StructArray,
};
use prisena_ocf::complete::{CompleteCause as Cause, CompleteControl as Control};
pub const LIST1: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/fixtures/manifest-list-v2-1-repacked-null.avro"
);
pub const LIST2: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/fixtures/manifest-list-v2-2-repacked-null.avro"
);
pub const MANIFEST: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/fixtures/pyiceberg-v2-data-repacked-null.avro"
);
pub fn header<C: Control>(
    i: &prisena_ocf::OcfInspection,
    kind: usize,
    _: &mut C,
) -> Result<(), Cause<C::Error>> {
    assert!(matches!(i.compression.as_str(), "null" | "deflate"));
    assert_eq!(
        i.schema[0].full_name.as_deref().unwrap(),
        if kind == 2 {
            "manifest_entry"
        } else {
            "manifest_file"
        }
    );
    assert_eq!(i.total_rows, if kind == 2 { 2 } else { 1 });
    assert_eq!(i.blocks.len(), if kind == 2 { 2 } else { 1 });
    assert_eq!(
        i.metadata
            .iter()
            .find(|m| m.key == "format-version")
            .unwrap()
            .value,
        b"2"
    );
    assert!(!i.metadata.iter().any(|m| m.key == "compression_level"));
    if kind == 2 {
        assert_eq!(
            i.metadata
                .iter()
                .find(|m| m.key == "content")
                .unwrap()
                .value,
            b"data"
        );
        assert_eq!(i.metadata.iter().find(|m| m.key == "schema").unwrap().value, br#"{"type":"struct","fields":[{"id":1,"name":"id","type":"long","required":false},{"id":2,"name":"category","type":"string","required":false},{"id":3,"name":"score","type":"double","required":false}],"schema-id":0,"identifier-field-ids":[]}"#);
        assert_eq!(
            i.metadata
                .iter()
                .find(|m| m.key == "partition-spec")
                .unwrap()
                .value,
            br#"[{"source-id":2,"field-id":1000,"transform":"identity","name":"category"}]"#
        );
        assert_eq!(
            i.metadata
                .iter()
                .find(|m| m.key == "partition-spec-id")
                .unwrap()
                .value,
            b"0"
        );
    }
    Ok(())
}
fn long(a: &dyn Array, row: usize) -> i64 {
    a.as_any().downcast_ref::<Int64Array>().unwrap().value(row)
}
fn int(a: &dyn Array, row: usize) -> i32 {
    a.as_any().downcast_ref::<Int32Array>().unwrap().value(row)
}
fn string(a: &dyn Array, row: usize) -> &str {
    a.as_any().downcast_ref::<StringArray>().unwrap().value(row)
}
pub fn rows<C: Control>(
    batch: &RecordBatch,
    kind: usize,
    seen: &mut usize,
    c: &mut C,
) -> Result<(), Cause<C::Error>> {
    if kind < 2 {
        assert_eq!(batch.num_columns(), 14);
        for row in 0..batch.num_rows() {
            assert_eq!(
                string(batch.column(0).as_ref(), row),
                if kind == 0 {
                    "iceberg-warehouse/people/metadata/794bd2ee-052c-449c-9a6f-3a88857c747f-m0.avro"
                } else {
                    "iceberg-warehouse_2/people/metadata/80064d99-bd75-4cf3-9b27-13a60f189039-m0.avro"
                }
            );
            assert_eq!(
                long(batch.column(1).as_ref(), row),
                if kind == 0 { 6658 } else { 6660 }
            );
            assert_eq!(int(batch.column(2).as_ref(), row), 0);
            assert_eq!(int(batch.column(3).as_ref(), row), 0);
            assert_eq!(long(batch.column(4).as_ref(), row), 1);
            assert_eq!(long(batch.column(5).as_ref(), row), 1);
            assert_eq!(
                long(batch.column(6).as_ref(), row),
                if kind == 0 {
                    6653143792592159268
                } else {
                    3083072880052097243
                }
            );
            assert_eq!(
                batch.schema().field(7).name(),
                if kind == 0 {
                    "added_data_files_count"
                } else {
                    "added_files_count"
                }
            );
            for n in 7..10 {
                assert_eq!(
                    int(batch.column(n).as_ref(), row),
                    if n == 7 { 1 } else { 0 }
                );
            }
            for n in 10..13 {
                assert_eq!(
                    long(batch.column(n).as_ref(), row),
                    if n == 10 { 1 } else { 0 }
                );
            }
            let p = batch
                .column(13)
                .as_any()
                .downcast_ref::<ListArray>()
                .unwrap();
            assert!(!p.is_null(row));
            assert_eq!(p.value_length(row), 0);
            *seen += 1;
        }
        return Ok(());
    }
    assert_eq!(batch.num_columns(), 5);
    let data = batch
        .column(4)
        .as_any()
        .downcast_ref::<StructArray>()
        .unwrap();
    let rules = [
        crate::raw_metrics::FieldRule {
            id: 1,
            bound: crate::raw_metrics::BoundRule {
                exact: Some(8),
                max: 8,
                utf8: false,
            },
        },
        crate::raw_metrics::FieldRule {
            id: 2,
            bound: crate::raw_metrics::BoundRule {
                exact: None,
                max: 64 * 1024,
                utf8: true,
            },
        },
        crate::raw_metrics::FieldRule {
            id: 3,
            bound: crate::raw_metrics::BoundRule {
                exact: Some(8),
                max: 8,
                utf8: false,
            },
        },
    ];
    for row in 0..batch.num_rows() {
        let i = *seen;
        assert!(i < 2);
        assert_eq!(int(batch.column(0).as_ref(), row), 1);
        for n in 1..4 {
            assert!(!batch.column(n).is_null(row));
            assert_eq!(
                long(batch.column(n).as_ref(), row),
                if n == 1 { 7 } else { 1 }
            );
        }
        assert_eq!(data.num_columns(), 17);
        assert_eq!(int(data.column(0).as_ref(), row), 0);
        assert_eq!(
            string(data.column(1).as_ref(), row),
            [
                "s3://bucket/table/data/category=c0/00000.parquet",
                "s3://bucket/table/data/category=c1/00001.parquet"
            ][i]
        );
        assert_eq!(string(data.column(2).as_ref(), row), "PARQUET");
        let part = data
            .column(3)
            .as_any()
            .downcast_ref::<StructArray>()
            .unwrap();
        assert_eq!(string(part.column(0).as_ref(), row), ["c0", "c1"][i]);
        assert_eq!(long(data.column(4).as_ref(), row), 100 + i as i64);
        assert_eq!(long(data.column(5).as_ref(), row), 1000 + i as i64);
        let raw = crate::raw_metrics::validate(
            data,
            row,
            &rules,
            crate::raw_metrics::Limits::default(),
            c,
        )?;
        assert!(raw.comparisons > 0);
        assert_eq!(
            (
                raw.schema_columns,
                raw.nonnull_columns,
                raw.numeric_pairs,
                raw.binary_pairs
            ),
            (63, 63, 10, 4)
        );
        for (n, pairs) in [(6, 3), (7, 3), (8, 3), (9, 1), (10, 2), (11, 2)] {
            let list = data.column(n).as_any().downcast_ref::<ListArray>().unwrap();
            assert_eq!(list.value_length(row), pairs);
            let vals = list
                .values()
                .as_any()
                .downcast_ref::<StructArray>()
                .unwrap();
            let start = list.value_offsets()[row] as usize;
            for k in 0..pairs as usize {
                let key = if n == 9 { 3 } else { k + 1 };
                assert_eq!(int(vals.column(0).as_ref(), start + k), key as i32);
                if n < 10 {
                    let expected = match n {
                        6 => (key * 10 + i) as i64,
                        7 => 100 + i as i64,
                        8 => [0, i as i64, 1][k],
                        9 => i as i64,
                        _ => unreachable!(),
                    };
                    assert_eq!(long(vals.column(1).as_ref(), start + k), expected);
                } else {
                    let value = vals
                        .column(1)
                        .as_any()
                        .downcast_ref::<BinaryArray>()
                        .unwrap()
                        .value(start + k);
                    if key == 1 {
                        assert_eq!(
                            value,
                            &(i as i64 + if n == 11 { 50 } else { 0 }).to_le_bytes()
                        );
                    } else {
                        assert_eq!(value, [b"c0", b"c1"][i]);
                    }
                }
            }
        }
        assert!(data.column(12).is_null(row));
        let offsets = data
            .column(13)
            .as_any()
            .downcast_ref::<ListArray>()
            .unwrap();
        assert_eq!(offsets.value_length(row), 1);
        assert_eq!(
            long(
                offsets.values().as_ref(),
                offsets.value_offsets()[row] as usize
            ),
            4
        );
        assert!(data.column(14).is_null(row));
        assert_eq!(int(data.column(15).as_ref(), row), 0);
        assert!(data.column(16).is_null(row));
        *seen += 1;
    }
    Ok(())
}
