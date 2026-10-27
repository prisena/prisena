//! Trusted official bytes through the PUBLISHED reader are a TEST oracle input.
//! This is neither the production checked helper nor a Task/P/W/native test.
//! All tests in this packet are UNCOMPILED/UNRUN.
use super::*;
use arrow_array::BooleanArray;
use bytes::Bytes;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;

fn trusted(bytes: &'static [u8]) -> Vec<RecordBatch> {
    ParquetRecordBatchReaderBuilder::try_new(Bytes::from_static(bytes))
        .unwrap()
        .with_batch_size(1)
        .build()
        .unwrap()
        .map(|batch| batch.unwrap())
        .collect()
}
fn values(batch: &RecordBatch, row: usize) -> (i32, String, bool) {
    let at = |name| batch.schema_ref().index_of(name).unwrap();
    let id = batch
        .column(at("id"))
        .as_any()
        .downcast_ref::<Int32Array>()
        .unwrap();
    let name = batch
        .column(at("name"))
        .as_any()
        .downcast_ref::<StringArray>()
        .unwrap();
    let active = batch
        .column(at("isActive"))
        .as_any()
        .downcast_ref::<BooleanArray>()
        .unwrap();
    assert!(!id.is_null(row) && !name.is_null(row) && !active.is_null(row));
    (id.value(row), name.value(row).to_owned(), active.value(row))
}

#[test]
fn authentic_single_log_change_and_new_base_group_match_independent_sql_and_h1_oracle() {
    // Exact original MOR archive, NOT regenerated data, copied COW fixture or
    // rows synthesized from the candidate's chosen output.
    let base10 = trusted(include_bytes!(
        "../../checks/mor_identity/testdata/base-10.parquet"
    ));
    let base20 = trusted(include_bytes!(
        "../../checks/mor_identity/testdata/base-20.parquet"
    ));
    let base30 = trusted(include_bytes!(
        "../../checks/mor_identity/testdata/base-30.parquet"
    ));
    let log10 = trusted(include_bytes!(
        "../../checks/mor_identity/testdata/log-10-content.parquet"
    ));
    let base_inputs = base10
        .iter()
        .map(|b| input(b, "10", 0))
        .chain(base20.iter().map(|b| input(b, "20", 1)))
        .chain(base30.iter().map(|b| input(b, "30", 2)))
        .collect::<Vec<_>>();
    let log_inputs = log10.iter().map(|b| input(b, "10", 0)).collect::<Vec<_>>();
    assert_eq!(
        base_inputs
            .iter()
            .map(|i| i.batch.num_rows())
            .sum::<usize>(),
        4
    );
    assert_eq!(
        log_inputs.iter().map(|i| i.batch.num_rows()).sum::<usize>(),
        1,
        "one ACTUALLY decoded log record makes one-change-per-key finite here"
    );
    let mut base = Vec::new();
    let mut logs = Vec::new();
    let mut base_at = Vec::new();
    let mut log_at = Vec::new();
    let stats = visit_identities(
        &base_inputs,
        &log_inputs,
        Limits::default(),
        || Ok::<_, ()>(()),
        |at, identity| {
            match at.side {
                Side::Base => {
                    base.push(identity);
                    base_at.push(at);
                }
                Side::Log => {
                    logs.push(identity);
                    log_at.push(at);
                }
            }
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(stats.rows, 5);
    assert_eq!(
        logs,
        [RowIdentity {
            key: "1",
            partition: "10",
            file_group: 0,
            ordering: 1234567890,
            deleted: false
        }]
    );
    assert!(
        base.iter()
            .any(|r| r.key == "4" && r.partition == "30" && r.file_group == 2),
        "Diana is a new BASE group, not a forbidden log-only group"
    );
    let mut all = Vec::new();
    let selected = merge_selection::visit(
        &base,
        &logs,
        merge_selection::Limits::default(),
        || Ok::<_, ()>(()),
        |selected| {
            let (inputs, at) = match selected.side {
                Side::Base => (&base_inputs, base_at[selected.ordinal]),
                Side::Log => (&log_inputs, log_at[selected.ordinal]),
            };
            all.push(values(inputs[at.batch].batch, at.row));
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(selected.selected_rows, 4);
    all.sort_by_key(|row| row.0);
    // Independent original Spark SQL: initial Alice/Bob/Carol; second INSERT
    // updates Alice=false and inserts Diana. No candidate code supplies these.
    assert_eq!(
        all,
        [
            (1, "Alice".into(), false),
            (2, "Bob".into(), false),
            (3, "Carol".into(), true),
            (4, "Diana".into(), true)
        ]
    );
    let mut filtered = Vec::new();
    merge_selection::visit(
        &base,
        &logs,
        merge_selection::Limits::default(),
        || Ok::<_, ()>(()),
        |selected| {
            let (inputs, at, partition) = match selected.side {
                Side::Base => (
                    &base_inputs,
                    base_at[selected.ordinal],
                    base[selected.ordinal].partition,
                ),
                Side::Log => (
                    &log_inputs,
                    log_at[selected.ordinal],
                    logs[selected.ordinal].partition,
                ),
            };
            if partition == "10" {
                filtered.push(values(inputs[at.batch].batch, at.row));
            }
            Ok(())
        },
    )
    .unwrap();
    filtered.sort_by_key(|row| row.0);
    assert_eq!(
        filtered,
        [(1, "Alice".into(), false), (3, "Carol".into(), true)],
        "matches existing H1 filtered snapshot oracle"
    );
    let mut base_only = base10
        .iter()
        .flat_map(|b| (0..b.num_rows()).map(move |row| values(b, row)))
        .collect::<Vec<_>>();
    base_only.sort_by_key(|row| row.0);
    assert_eq!(
        base_only,
        [(1, "Alice".into(), true), (3, "Carol".into(), true)]
    );
    assert_ne!(filtered, base_only);
    assert!(
        !all.iter().any(|row| row.0 == 1 && row.2),
        "a mutable isActive=true filter must be applied AFTER merge, not expose old Alice"
    );
}
