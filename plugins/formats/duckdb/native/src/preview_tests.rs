//! Real native bounded windows with finite fence witnesses. These direct leaf
//! fixtures do not qualify a submitted Job or confined app/Worker pair.
use super::*;
use crate::preview::{PreviewRequest, Window, read_window};
use datafusion::arrow::array::Int64Array;
use prisena_plugin_sdk::tabular_frame::decode_frame;
use std::cell::Cell;

fn request(session: &DuckDbSession, name: &str) -> PreviewRequest {
    PreviewRequest {
        table: session
            .database
            .catalog()
            .tables()
            .position(|table| table.name() == name)
            .unwrap() as u32,
    }
}
fn window(offset: u64, limit: u64) -> Window {
    Window {
        offset,
        limit,
        payload_bytes: 2 * MIB,
    }
}
fn ids(bytes: &[u8]) -> (serde_json::Value, Vec<i64>) {
    let (header, _, batches) = decode_frame(bytes);
    let ids = batches
        .iter()
        .flat_map(|batch| {
            batch
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .values()
                .iter()
                .copied()
        })
        .collect();
    (header, ids)
}

#[test]
fn native_preview_ipc_preserves_i64_extrema_beyond_f64_and_empty_values_vs_null() {
    let _serial = NATIVE_FIXTURE.lock().unwrap();
    let fixture = Fixture::new(
        "CREATE TABLE scalars(id INTEGER,i64_value BIGINT,u64_value UBIGINT,flag BOOLEAN,text VARCHAR,bytes BLOB); INSERT INTO scalars VALUES (0,'-9223372036854775808'::BIGINT,0,false,'',from_hex('')),(1,'9223372036854775807'::BIGINT,'18446744073709551615'::UBIGINT,true,'a'||chr(0)||'β',from_hex('00ff00')),(2,'9007199254740993'::BIGINT,'9007199254740993'::UBIGINT,false,'β',from_hex('ff')),(3,NULL,NULL,NULL,NULL,NULL)",
    );
    let session = fixture.open();
    let before_calls = Cell::new(0);
    let after_calls = Cell::new(0);
    let frame = read_window(
        &session,
        request(&session, "scalars"),
        window(0, 10),
        &|| {
            before_calls.set(before_calls.get() + 1);
            Ok(())
        },
        &|| {
            after_calls.set(after_calls.get() + 1);
            Ok(())
        },
    )
    .unwrap();
    let (header, schema, batches) = decode_frame(&frame);
    assert_eq!(header["retainedRows"], 4);
    assert_eq!(
        schema.field(1).data_type(),
        &datafusion::arrow::datatypes::DataType::Int64
    );
    assert_eq!(
        schema.field(2).data_type(),
        &datafusion::arrow::datatypes::DataType::UInt64
    );
    let mut seen = [false; 4];
    for batch in &batches {
        let ids = batch
            .column(0)
            .as_any()
            .downcast_ref::<datafusion::arrow::array::Int32Array>()
            .unwrap();
        let signed = batch
            .column(1)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap();
        let unsigned = batch
            .column(2)
            .as_any()
            .downcast_ref::<datafusion::arrow::array::UInt64Array>()
            .unwrap();
        let flags = batch
            .column(3)
            .as_any()
            .downcast_ref::<datafusion::arrow::array::BooleanArray>()
            .unwrap();
        let text = batch
            .column(4)
            .as_any()
            .downcast_ref::<datafusion::arrow::array::StringArray>()
            .unwrap();
        let bytes = batch
            .column(5)
            .as_any()
            .downcast_ref::<datafusion::arrow::array::BinaryArray>()
            .unwrap();
        for row in 0..batch.num_rows() {
            let id = usize::try_from(ids.value(row)).unwrap();
            assert!(id < seen.len() && !seen[id]);
            seen[id] = true;
            if id == 3 {
                for column in &batch.columns()[1..] {
                    assert!(column.is_null(row));
                }
            } else {
                for column in &batch.columns()[1..] {
                    assert!(column.is_valid(row));
                }
                // Assert typed IPC values, never a JSON/f64 rendering.
                assert_eq!(
                    signed.value(row),
                    [i64::MIN, i64::MAX, 9_007_199_254_740_993][id]
                );
                assert_eq!(
                    unsigned.value(row),
                    [0, u64::MAX, 9_007_199_254_740_993][id]
                );
                assert_eq!(flags.value(row), [false, true, false][id]);
                assert_eq!(text.value(row), ["", "a\0β", "β"][id]);
                assert_eq!(bytes.value(row), [&[][..], &[0, 255, 0], &[255]][id]);
            }
        }
    }
    assert!(seen.into_iter().all(|value| value));
    assert!(before_calls.get() > 0);
    assert_eq!(after_calls.get(), 1);
    session.source.ensure_unchanged().unwrap();
}

#[test]
fn selected_window_crosses_native_chunks_without_claiming_unobserved_total() {
    let _serial = NATIVE_FIXTURE.lock().unwrap();
    let fixture = Fixture::new("CREATE TABLE t AS SELECT i AS id FROM range(4097) r(i)");
    let session = fixture.open();
    let frame = read_window(
        &session,
        request(&session, "t"),
        window(2045, 17),
        &|| Ok(()),
        &|| Ok(()),
    )
    .unwrap();
    let (header, values) = ids(&frame);
    assert_eq!(values, (2045..2062).collect::<Vec<_>>());
    assert_eq!(header["offset"], 2045);
    assert_eq!(header["limit"], 17);
    assert_eq!(header["retainedRows"], 17);
    assert!(header["total"].is_null());
    assert_eq!(header["scope"][0]["label"], "main");
    assert_eq!(header["scope"][1]["label"], "t");
    let frame = read_window(
        &session,
        request(&session, "t"),
        window(9999, 17),
        &|| Ok(()),
        &|| Ok(()),
    )
    .unwrap();
    let (header, values) = ids(&frame);
    assert!(values.is_empty());
    assert_eq!(header["total"], 4097);
    assert_eq!(header["offset"], 4097);
}

#[test]
fn empty_table_keeps_real_schema_and_invalid_windows_fail_without_native_work() {
    let _serial = NATIVE_FIXTURE.lock().unwrap();
    let fixture = Fixture::new("CREATE TABLE empty_table (id BIGINT)");
    let session = fixture.open();
    let frame = read_window(
        &session,
        request(&session, "empty_table"),
        window(0, 10),
        &|| Ok(()),
        &|| Ok(()),
    )
    .unwrap();
    let (header, values) = ids(&frame);
    assert!(values.is_empty());
    assert_eq!(header["total"], 0);
    assert_eq!(header["columns"][0]["name"], "id");
    for limit in [0, 101] {
        let failure = read_window(
            &session,
            request(&session, "empty_table"),
            window(0, limit),
            &|| panic!("invalid window has no read"),
            &|| Ok(()),
        )
        .unwrap_err();
        assert_eq!(failure.code, "invalidWindow");
    }
    let failure = read_window(
        &session,
        PreviewRequest { table: u32::MAX },
        window(0, 10),
        &|| panic!("invalid identity has no read"),
        &|| Ok(()),
    )
    .unwrap_err();
    assert_eq!(failure.code, "invalidRequest");
}

#[test]
fn cancellation_encoding_and_final_fence_refusal_release_cursor_for_recovery() {
    let _serial = NATIVE_FIXTURE.lock().unwrap();
    let fixture = Fixture::new("CREATE TABLE t AS SELECT i AS id FROM range(211) r(i)");
    let session = fixture.open();
    let checks = Cell::new(0);
    let failure = read_window(
        &session,
        request(&session, "t"),
        window(95, 17),
        &|| {
            checks.set(checks.get() + 1);
            if checks.get() >= 3 {
                Err(AdapterFailure::canceled())
            } else {
                Ok(())
            }
        },
        &|| Ok(()),
    )
    .unwrap_err();
    assert_eq!(failure, AdapterFailure::canceled());
    let failure = read_window(
        &session,
        request(&session, "t"),
        Window {
            payload_bytes: 1,
            ..window(0, 17)
        },
        &|| Ok(()),
        &|| Ok(()),
    )
    .unwrap_err();
    assert_eq!(failure.code, "resultTooLarge");
    let final_failure = AdapterFailure::new("sourceChanged", "preview-final-witness");
    let failure = read_window(
        &session,
        request(&session, "t"),
        window(0, 17),
        &|| Ok(()),
        &|| Err(final_failure.clone()),
    )
    .unwrap_err();
    assert_eq!(failure, final_failure);
    // More successive scans than the simultaneous native connection cap prove
    // all refusal paths released their own cursor/permit before retry.
    for _ in 0..9 {
        let frame = read_window(
            &session,
            request(&session, "t"),
            window(0, 17),
            &|| Ok(()),
            &|| Ok(()),
        )
        .unwrap();
        assert_eq!(ids(&frame).1, (0..17).collect::<Vec<_>>());
    }
}

#[test]
fn views_generated_columns_and_unsupported_whole_tables_are_never_executed() {
    let _serial = NATIVE_FIXTURE.lock().unwrap();
    let fixture = Fixture::new(
        "CREATE TABLE t (id BIGINT); CREATE VIEW v AS SELECT id FROM t; CREATE TABLE g (id BIGINT, computed BIGINT GENERATED ALWAYS AS (id + 1)); CREATE TABLE u (id BIGINT, nested BIGINT[])",
    );
    let session = fixture.open();
    for name in ["v", "g", "u"] {
        let failure = read_window(
            &session,
            request(&session, name),
            window(0, 10),
            &|| panic!("unavailable table has no native scan"),
            &|| Ok(()),
        )
        .unwrap_err();
        assert_eq!(failure.code, "duckdbRowsUnavailable");
    }
}

#[test]
fn byte_limited_wide_window_stops_before_retaining_the_whole_requested_population() {
    let _serial = NATIVE_FIXTURE.lock().unwrap();
    let mut sql = String::from("CREATE TABLE wide AS SELECT i AS id");
    for column in 0..63 {
        sql.push_str(&format!(", repeat('x', 4096) AS c{column}"));
    }
    sql.push_str(" FROM range(100) r(i)");
    let fixture = Fixture::new(&sql);
    let session = fixture.open();
    let frame = read_window(
        &session,
        request(&session, "wide"),
        window(0, 100),
        &|| Ok(()),
        &|| Ok(()),
    )
    .unwrap();
    let (header, values) = ids(&frame);
    assert!(frame.len() as u64 <= 2 * MIB);
    assert_eq!(header["byteLimited"], true);
    assert!(header["total"].is_null());
    assert!(!values.is_empty() && values.len() < 100);
    assert_eq!(values, (0..values.len() as i64).collect::<Vec<_>>());
}
