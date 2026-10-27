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
