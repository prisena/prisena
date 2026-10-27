//! Real native streaming paths; fixture SQL never enters the public scan API.
use super::*;
use crate::{ScanAccount, ScanLimits};
use arrow_array::Array;

fn hold_original_read_lease(file: &File) {
    let mut lock = unsafe { std::mem::zeroed::<libc::flock>() };
    lock.l_type = libc::F_RDLCK;
    lock.l_whence = libc::SEEK_SET as i16;
    assert_eq!(
        unsafe { libc::fcntl(file.as_raw_fd(), libc::F_OFD_SETLK, &lock) },
        0
    );
}

fn with_database(sql: &str, run: impl FnOnce(&Database, &OperationControl<'_>)) {
    let temporary = tempfile::tempdir().unwrap();
    let path = temporary.path().join("rows.duckdb");
    {
        let mut writer = FixtureWriter::open(&path);
        writer.execute(sql);
        writer.execute("CHECKPOINT");
    }
    let cancelled = AtomicBool::new(false);
    let control = control(&cancelled);
    let database = Database::open(
        Arc::new(File::open(path).unwrap()),
        OpenLimits::default(),
        &control,
    )
    .unwrap();
    run(&database, &control);
}
fn table(database: &Database, name: &str) -> TableId {
    database
        .catalog()
        .tables()
        .find(|table| table.name() == name)
        .unwrap()
        .id()
}
fn scan(
    database: &Database,
    name: &str,
    projection: &[usize],
    limits: ScanLimits,
    control: &OperationControl<'_>,
) -> (ScanCursor, ScanValueRetirement) {
    let (account, retirement) = ScanAccount::new(limits, ()).unwrap();
    (
        database
            .scan(table(database, name), projection, account, control)
            .unwrap(),
        retirement,
    )
}

#[test]
fn native_streaming_preserves_primitive_extrema_nulls_string_nul_blob_and_timestamp_units() {
    let _native_test_guard = native_fixture_guard();
    with_database(
        "CREATE TABLE t AS SELECT true AS b, '-128'::TINYINT AS i8, '-32768'::SMALLINT AS i16, '-2147483648'::INTEGER AS i32, '-9223372036854775808'::BIGINT AS i64, 255::UTINYINT AS u8, 65535::USMALLINT AS u16, 4294967295::UINTEGER AS u32, 18446744073709551615::UBIGINT AS u64, 1.25::FLOAT AS f32, -2.5::DOUBLE AS f64, 'a'||chr(0)||'β' AS s, from_hex('00ff00') AS blob, DATE '1970-01-03' AS d, '1970-01-01 00:00:02'::TIMESTAMP_S AS ts, '1970-01-01 00:00:02.003'::TIMESTAMP_MS AS tm, '1970-01-01 00:00:02.003004'::TIMESTAMP AS tu, '1970-01-01 00:00:02.003004005'::TIMESTAMP_NS AS tn, '1970-01-01 00:00:02+00'::TIMESTAMPTZ AS tz; INSERT INTO t VALUES(NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL)",
        |database, control| {
            let (mut cursor, retirement) = scan(
                database,
                "t",
                &(0..19).collect::<Vec<_>>(),
                ScanLimits::default(),
                control,
            );
            let batch = cursor.next_batch(control).unwrap().unwrap();
            assert_eq!(batch.num_rows(), 2);
            macro_rules! value {
                ($at:expr,$ty:ty,$expected:expr) => {
                    let array = batch.column($at).as_any().downcast_ref::<$ty>().unwrap();
                    assert_eq!(array.value(0), $expected);
                    assert!(array.is_null(1));
                };
            }
            value!(0, arrow_array::BooleanArray, true);
            value!(1, arrow_array::Int8Array, i8::MIN);
            value!(2, arrow_array::Int16Array, i16::MIN);
            value!(3, arrow_array::Int32Array, i32::MIN);
            value!(4, arrow_array::Int64Array, i64::MIN);
            value!(5, arrow_array::UInt8Array, u8::MAX);
            value!(6, arrow_array::UInt16Array, u16::MAX);
            value!(7, arrow_array::UInt32Array, u32::MAX);
            value!(8, arrow_array::UInt64Array, u64::MAX);
            value!(9, arrow_array::Float32Array, 1.25_f32);
            value!(10, arrow_array::Float64Array, -2.5_f64);
            value!(11, arrow_array::StringArray, "a\0β");
            value!(12, arrow_array::BinaryArray, &[0, 255, 0][..]);
            value!(13, arrow_array::Date32Array, 2);
            value!(14, arrow_array::TimestampSecondArray, 2);
            value!(15, arrow_array::TimestampMillisecondArray, 2003);
            value!(16, arrow_array::TimestampMicrosecondArray, 2_003_004);
            value!(17, arrow_array::TimestampNanosecondArray, 2_003_004_005);
            value!(18, arrow_array::TimestampMicrosecondArray, 2_000_000);
            assert_eq!(
                batch.schema().field(18).data_type(),
                &arrow_schema::DataType::Timestamp(
                    arrow_schema::TimeUnit::Microsecond,
                    Some(Arc::from("UTC"))
                )
            );
            assert!(cursor.next_batch(control).unwrap().is_none());
            assert!(retirement.retire().is_err());
            drop(batch);
            retirement.retire().unwrap();
        },
    );
}

#[test]
fn native_special_floats_false_and_empty_values_match_persisted_capi_vectors() {
    let _native_test_guard = native_fixture_guard();
    with_database(
        "CREATE TABLE special(id INTEGER,f32 FLOAT,f64 DOUBLE,b BOOLEAN,s VARCHAR,blob BLOB); INSERT INTO special VALUES (0,'NaN'::FLOAT,'NaN'::DOUBLE,false,'',from_hex('')),(1,'Infinity'::FLOAT,'Infinity'::DOUBLE,true,'β',from_hex('00ff00')),(2,'-Infinity'::FLOAT,'-Infinity'::DOUBLE,false,'a'||chr(0)||'β',from_hex('ff')),(3,'-0'::FLOAT,'-0'::DOUBLE,true,'',from_hex('')),(4,'0'::FLOAT,'0'::DOUBLE,false,'',from_hex('')),(5,NULL,NULL,NULL,NULL,NULL)",
        |database, control| {
            // The fixture writer has checkpointed and closed before Open.
            // Read the same persisted file through native C API vectors,
            // independently of our Arrow copier. In particular, an engine's
            // own storage normalization of -0 is not a copier failure.
            let native_bits = {
                struct Chunk(ffi::duckdb_data_chunk);
                impl Drop for Chunk {
                    fn drop(&mut self) {
                        unsafe { ffi::duckdb_destroy_data_chunk(&mut self.0) };
                    }
                }
                let native = database.owner.get().native.lock().unwrap();
                let connection = Connection::new(&native, control).unwrap();
                let result = connection
                    .query(c"SELECT f32,f64 FROM special WHERE id<5 ORDER BY id")
                    .unwrap();
                let chunk = Chunk(unsafe { ffi::duckdb_result_get_chunk(result.raw, 0) });
                assert!(!chunk.0.is_null());
                assert_eq!(unsafe { ffi::duckdb_data_chunk_get_size(chunk.0) }, 5);
                assert_eq!(
                    unsafe { ffi::duckdb_data_chunk_get_column_count(chunk.0) },
                    2
                );
                let v32 = unsafe { ffi::duckdb_data_chunk_get_vector(chunk.0, 0) };
                let v64 = unsafe { ffi::duckdb_data_chunk_get_vector(chunk.0, 1) };
                assert!(!v32.is_null() && !v64.is_null());
                for vector in [v32, v64] {
                    for row in 0..5 {
                        assert!(unsafe {
                            ffi::duckdb_validity_row_is_valid(
                                ffi::duckdb_vector_get_validity(vector),
                                row,
                            )
                        });
                    }
                }
                let f32s = unsafe { ffi::duckdb_vector_get_data(v32) }.cast::<f32>();
                let f64s = unsafe { ffi::duckdb_vector_get_data(v64) }.cast::<f64>();
                assert!(!f32s.is_null() && !f64s.is_null());
                (
                    std::array::from_fn::<_, 5, _>(|i| {
                        unsafe { f32s.add(i).read_unaligned() }.to_bits()
                    }),
                    std::array::from_fn::<_, 5, _>(|i| {
                        unsafe { f64s.add(i).read_unaligned() }.to_bits()
                    }),
                )
            };
            assert!(f32::from_bits(native_bits.0[0]).is_nan());
            assert!(f64::from_bits(native_bits.1[0]).is_nan());
            assert_eq!(f32::from_bits(native_bits.0[1]), f32::INFINITY);
            assert_eq!(f64::from_bits(native_bits.1[1]), f64::INFINITY);
            assert_eq!(f32::from_bits(native_bits.0[2]), f32::NEG_INFINITY);
            assert_eq!(f64::from_bits(native_bits.1[2]), f64::NEG_INFINITY);
            for i in [3, 4] {
                assert_eq!(f32::from_bits(native_bits.0[i]), 0.0);
                assert_eq!(f64::from_bits(native_bits.1[i]), 0.0);
            }
            let (mut cursor, retirement) = scan(
                database,
                "special",
                &[0, 1, 2, 3, 4, 5],
                ScanLimits::default(),
                control,
            );
            let batch = cursor.next_batch(control).unwrap().unwrap();
            assert_eq!(batch.num_rows(), 6);
            let ids = batch
                .column(0)
                .as_any()
                .downcast_ref::<arrow_array::Int32Array>()
                .unwrap();
            let f32s = batch
                .column(1)
                .as_any()
                .downcast_ref::<arrow_array::Float32Array>()
                .unwrap();
            let f64s = batch
                .column(2)
                .as_any()
                .downcast_ref::<arrow_array::Float64Array>()
                .unwrap();
            let bools = batch
                .column(3)
                .as_any()
                .downcast_ref::<arrow_array::BooleanArray>()
                .unwrap();
            let texts = batch
                .column(4)
                .as_any()
                .downcast_ref::<arrow_array::StringArray>()
                .unwrap();
            let blobs = batch
                .column(5)
                .as_any()
                .downcast_ref::<arrow_array::BinaryArray>()
                .unwrap();
            let mut seen = [false; 6];
            for row in 0..batch.num_rows() {
                let id = usize::try_from(ids.value(row)).unwrap();
                assert!(id < seen.len() && !seen[id]);
                seen[id] = true;
                if id == 5 {
                    for column in &batch.columns()[1..] {
                        assert!(column.is_null(row));
                    }
                } else {
                    for column in &batch.columns()[1..] {
                        assert!(column.is_valid(row));
                    }
                    assert_eq!(f32s.value(row).to_bits(), native_bits.0[id]);
                    assert_eq!(f64s.value(row).to_bits(), native_bits.1[id]);
                    assert_eq!(bools.value(row), [false, true, false, true, false][id]);
                    assert_eq!(texts.value(row), ["", "β", "a\0β", "", ""][id]);
                    assert_eq!(
                        blobs.value(row),
                        [&[][..], &[0, 255, 0], &[255], &[], &[]][id]
                    );
                }
            }
            assert!(seen.into_iter().all(|value| value));
            assert!(cursor.next_batch(control).unwrap().is_none());
            assert!(
                retirement.retire().is_err(),
                "the actual batch still retains its original payment"
            );
            drop(batch);
            retirement.retire().unwrap();
            database.check_source(control).unwrap();
        },
    );
}

#[test]
fn actual_projection_skips_huge_unselected_values_reorders_duplicates_and_preserves_zero_column_counts()
 {
    let _native_test_guard = native_fixture_guard();
    with_database(
        "CREATE TABLE t AS SELECT i::INTEGER AS i, repeat('x',4097) AS huge FROM range(5000) r(i)",
        |database, control| {
            let (mut cursor, retirement) =
                scan(database, "t", &[0, 0], ScanLimits::default(), control);
            let mut count = 0;
            while let Some(batch) = cursor.next_batch(control).unwrap() {
                assert_eq!(batch.column(0), batch.column(1));
                count += batch.num_rows();
            }
            assert_eq!(count, 5000);
            retirement.retire().unwrap();
            let (mut cursor, retirement) =
                scan(database, "t", &[1], ScanLimits::default(), control);
            assert_eq!(
                cursor.next_batch(control).unwrap_err().code,
                ErrorCode::CapacityExceeded
            );
            retirement.retire().unwrap();
            let (mut cursor, retirement) = scan(
                database,
                "t",
                &[],
                ScanLimits {
                    batch_rows: 31,
                    ..ScanLimits::default()
                },
                control,
            );
            let mut count = 0;
            while let Some(batch) = cursor.next_batch(control).unwrap() {
                assert_eq!(batch.num_columns(), 0);
                assert!(batch.num_rows() <= 31);
                count += batch.num_rows();
            }
            assert_eq!(count, 5000);
            retirement.retire().unwrap();
        },
    );
}

#[test]
fn thirty_three_duplicate_ordinals_fit_one_funded_schema_and_retire_all_original_anchors() {
    let _native_test_guard = native_fixture_guard();
    struct Keeper(Arc<AtomicUsize>);
    impl Drop for Keeper {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    with_database(
        "CREATE TABLE t AS SELECT 7::INTEGER AS i",
        |database, control| {
            let limits = ScanLimits {
                managed_bytes: 64 * 1024,
                array_slots: 33,
                buffer_slots: 33,
                ..ScanLimits::default()
            };
            let drops = Arc::new(AtomicUsize::new(0));
            let (account, retirement) =
                ScanAccount::new(limits, Keeper(Arc::clone(&drops))).unwrap();
            let before = retirement.snapshot().unwrap();
            let mut cursor = database
                .scan(table(database, "t"), &[0; 33], account, control)
                .unwrap();
            let schema = cursor.schema().unwrap();
            assert_eq!(schema.fields().len(), 33);
            let batch = cursor.next_batch(control).unwrap().unwrap();
            assert_eq!((batch.num_columns(), batch.num_rows()), (33, 1));
            for column in batch.columns() {
                assert_eq!(
                    column
                        .as_any()
                        .downcast_ref::<arrow_array::Int32Array>()
                        .unwrap()
                        .value(0),
                    7
                );
            }
            cursor.close().unwrap();
            assert!(retirement.retire().is_err());
            drop(batch);
            assert!(
                retirement.retire().is_err(),
                "escaped projected schema remains an original paid consumer"
            );
            drop(schema);
            retirement.retire().unwrap();
            let after = retirement.snapshot().unwrap();
            assert_eq!(after.live_capacity, before.live_capacity);
            assert!(after.peak_reserved_capacity <= limits.managed_bytes);
            assert!(after.retained_control_capacity > before.retained_control_capacity);
            assert_eq!(drops.load(Ordering::SeqCst), 0);
            drop(retirement);
            assert_eq!(drops.load(Ordering::SeqCst), 1);
        },
    );
}

#[test]
fn partial_chunk_copy_obeys_combined_buffer_capacity_and_empty_tables_are_real_eof() {
    let _native_test_guard = native_fixture_guard();
    with_database(
        "CREATE TABLE t AS SELECT i::BIGINT AS a, i::BIGINT AS b FROM range(100) r(i); CREATE TABLE empty(i INTEGER)",
        |database, control| {
            let limits = ScanLimits {
                batch_buffer_bytes: 40,
                ..ScanLimits::default()
            };
            let (mut cursor, retirement) = scan(database, "t", &[0, 1], limits, control);
            let mut count = 0;
            while let Some(batch) = cursor.next_batch(control).unwrap() {
                assert!(batch.num_rows() <= 2);
                count += batch.num_rows();
            }
            assert_eq!(count, 100);
            retirement.retire().unwrap();
            let (mut cursor, retirement) =
                scan(database, "empty", &[0], ScanLimits::default(), control);
            assert!(cursor.next_batch(control).unwrap().is_none());
            retirement.retire().unwrap();
        },
    );
}

#[test]
fn sixty_four_nullable_wide_columns_split_a_native_vector_before_the_one_mib_cap() {
    let _native_test_guard = native_fixture_guard();
    let columns = (0..64)
        .map(|i| format!("NULL::BIGINT AS c{i}"))
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!("CREATE TABLE t AS SELECT {columns} FROM range(2048)");
    with_database(&sql, |database, control| {
        let (mut cursor, retirement) = scan(
            database,
            "t",
            &(0..64).collect::<Vec<_>>(),
            ScanLimits::default(),
            control,
        );
        let mut total = 0;
        let mut batches = 0;
        while let Some(batch) = cursor.next_batch(control).unwrap() {
            assert!(batch.num_rows() < 2048);
            assert!(
                batch
                    .columns()
                    .iter()
                    .map(|array| array.get_buffer_memory_size())
                    .sum::<usize>()
                    <= 1024 * 1024
            );
            assert!(
                batch
                    .columns()
                    .iter()
                    .all(|array| array.null_count() == batch.num_rows())
            );
            total += batch.num_rows();
            batches += 1;
        }
        assert_eq!(total, 2048);
        assert!(batches >= 2);
        retirement.retire().unwrap();
    });
}

#[test]
fn whole_table_policy_refuses_generated_views_and_unsupported_types_before_prepare() {
    let _native_test_guard = native_fixture_guard();
    with_database(
        "CREATE TABLE generated(i INTEGER,g INTEGER GENERATED ALWAYS AS(i+1));CREATE TABLE nested(i INTEGER,a INTEGER[]);CREATE VIEW v AS SELECT 1 AS i",
        |database, control| {
            for name in ["generated", "nested", "v"] {
                let (account, retirement) = ScanAccount::new(ScanLimits::default(), ()).unwrap();
                let result = database.scan(table(database, name), &[0], account, control);
                assert!(matches!(result,Err(error) if error.code==ErrorCode::UnsupportedRows));
                retirement.retire().unwrap();
            }
        },
    );
}

#[test]
fn ordinary_persisted_default_sequence_is_not_evaluated_by_fixed_column_projection() {
    let _native_test_guard = native_fixture_guard();
    with_database(
        "CREATE SEQUENCE seq START 5;CREATE TABLE t(i BIGINT DEFAULT nextval('seq'));INSERT INTO t DEFAULT VALUES",
        |database, control| {
            let (mut cursor, retirement) =
                scan(database, "t", &[0], ScanLimits::default(), control);
            let batch = cursor.next_batch(control).unwrap().unwrap();
            assert_eq!(
                batch
                    .column(0)
                    .as_any()
                    .downcast_ref::<arrow_array::Int64Array>()
                    .unwrap()
                    .value(0),
                5
            );
            cursor.close().unwrap();
            drop(batch);
            retirement.retire().unwrap();
            // A read-only sequence nextval would fail. Repeating the admitted scan
            // still reads the stored value, rather than invoking its declaration.
            let (mut cursor, retirement) =
                scan(database, "t", &[0], ScanLimits::default(), control);
            let batch = cursor.next_batch(control).unwrap().unwrap();
            assert_eq!(
                batch
                    .column(0)
                    .as_any()
                    .downcast_ref::<arrow_array::Int64Array>()
                    .unwrap()
                    .value(0),
                5
            );
            drop(batch);
            cursor.close().unwrap();
            retirement.retire().unwrap();
        },
    );
}

#[test]
fn nonfinite_date_and_timestamp_are_explicitly_unavailable() {
    let _native_test_guard = native_fixture_guard();
    with_database(
        "CREATE TABLE d AS SELECT DATE 'infinity' AS value;CREATE TABLE t AS SELECT TIMESTAMP '-infinity' AS value",
        |database, control| {
            for name in ["d", "t"] {
                let (mut cursor, retirement) =
                    scan(database, name, &[0], ScanLimits::default(), control);
                assert_eq!(
                    cursor.next_batch(control).unwrap_err().code,
                    ErrorCode::UnsupportedRows
                );
                retirement.retire().unwrap();
            }
        },
    );
}

#[test]
fn independent_scan_connections_progress_with_live_batches_and_fail_closed_at_the_finite_cap() {
    let _native_test_guard = native_fixture_guard();
    with_database(
        "CREATE TABLE t AS SELECT i::BIGINT AS i FROM range(5000) r(i)",
        |database, control| {
            let (mut first, one) = scan(database, "t", &[0], ScanLimits::default(), control);
            let retained = first.next_batch(control).unwrap().unwrap();
            let (mut second, two) = scan(database, "t", &[0], ScanLimits::default(), control);
            let other = second.next_batch(control).unwrap().unwrap();
            assert!(other.num_rows() > 0);
            let mut remaining = Vec::new();
            for _ in 0..6 {
                remaining.push(scan(database, "t", &[0], ScanLimits::default(), control));
            }
            let (account, retirement) = ScanAccount::new(ScanLimits::default(), ()).unwrap();
            assert!(
                matches!(database.scan(table(database,"t"),&[0],account,control),Err(error) if error.code==ErrorCode::NativeOwnerLimit)
            );
            retirement.retire().unwrap();
            first.close().unwrap();
            second.close().unwrap();
            drop(retained);
            drop(other);
            one.retire().unwrap();
            two.retire().unwrap();
            for (mut cursor, retirement) in remaining {
                cursor.close().unwrap();
                retirement.retire().unwrap();
            }
        },
    );
}

#[test]
fn exact_weak_stop_generation_does_not_cancel_another_or_later_connection() {
    let _native_test_guard = native_fixture_guard();
    with_database(
        "CREATE TABLE t AS SELECT i::INTEGER AS i FROM range(5000) r(i)",
        |database, control| {
            let (mut first, one) = scan(database, "t", &[0], ScanLimits::default(), control);
            let stop = first.stop_handle().unwrap();
            let stale = stop.share().unwrap();
            let (mut second, two) = scan(database, "t", &[0], ScanLimits::default(), control);
            stop.request_stop();
            assert_eq!(
                first.next_batch(control).unwrap_err().code,
                ErrorCode::Cancelled
            );
            assert!(
                one.retire().is_err(),
                "weak native controls remain paid after connection close"
            );
            drop(stop);
            drop(stale);
            one.retire().unwrap();
            let batch = second.next_batch(control).unwrap().unwrap();
            drop(batch);
            second.close().unwrap();
            two.retire().unwrap();
            let (mut later, last) = scan(database, "t", &[0], ScanLimits::default(), control);
            let batch = later.next_batch(control).unwrap().unwrap();
            drop(batch);
            later.close().unwrap();
            later.close().unwrap();
            assert!(later.next_batch(control).unwrap().is_none());
            last.retire().unwrap();
        },
    );
}

#[test]
fn every_cooperative_scan_fence_preserves_cleanup_and_allows_a_fresh_execution() {
    let _native_test_guard = native_fixture_guard();
    with_database(
        "CREATE TABLE t AS SELECT 7::INTEGER AS i",
        |database, base| {
            let calls = AtomicUsize::new(0);
            let count = || {
                calls.fetch_add(1, Ordering::SeqCst);
                Ok(())
            };
            let counted = OperationControl {
                deadline: base.deadline,
                cancelled: base.cancelled,
                checkpoint: Some(&count),
            };
            let (mut cursor, retirement) =
                scan(database, "t", &[0], ScanLimits::default(), &counted);
            while cursor.next_batch(&counted).unwrap().is_some() {}
            retirement.retire().unwrap();
            let total = calls.load(Ordering::SeqCst);
            assert!(total > 10 && total < 128);
            for fail_at in 1..=total {
                let calls = AtomicUsize::new(0);
                let fail = || {
                    if calls.fetch_add(1, Ordering::SeqCst) + 1 == fail_at {
                        Err(Error::new(ErrorCode::SourceChanged, "injected-final-fence"))
                    } else {
                        Ok(())
                    }
                };
                let guarded = OperationControl {
                    deadline: base.deadline,
                    cancelled: base.cancelled,
                    checkpoint: Some(&fail),
                };
                let (account, retirement) = ScanAccount::new(ScanLimits::default(), ()).unwrap();
                let result = database.scan(table(database, "t"), &[0], account, &guarded);
                let error = match result {
                    Err(error) => error,
                    Ok(mut cursor) => loop {
                        match cursor.next_batch(&guarded) {
                            Err(error) => break error,
                            Ok(Some(batch)) => drop(batch),
                            Ok(None) => panic!("cooperative fence {fail_at} was skipped"),
                        }
                    },
                };
                assert_eq!(error.code, ErrorCode::SourceChanged);
                assert_eq!(database.owner.get().scans.load(Ordering::Acquire), 0);
                retirement.retire().unwrap();
            }
            let (mut cursor, retirement) = scan(database, "t", &[0], ScanLimits::default(), base);
            assert!(cursor.next_batch(base).unwrap().is_some());
            cursor.close().unwrap();
            retirement.retire().unwrap();
        },
    );
}

#[test]
fn checkpoint_unwind_preserves_owned_native_out_handles_and_the_original_panic() {
    let _native_test_guard = native_fixture_guard();
    const SQL: &str = "CREATE TABLE t AS SELECT 7::INTEGER AS i";
    let total = AtomicUsize::new(0);
    with_database(SQL, |database, base| {
        let count = || {
            total.fetch_add(1, Ordering::SeqCst);
            Ok(())
        };
        let control = OperationControl {
            deadline: base.deadline,
            cancelled: base.cancelled,
            checkpoint: Some(&count),
        };
        let (mut cursor, retirement) = scan(database, "t", &[0], ScanLimits::default(), &control);
        while cursor.next_batch(&control).unwrap().is_some() {}
        retirement.retire().unwrap();
    });
    let total = total.load(Ordering::SeqCst);
    assert!(total > 10 && total < 128);
    let mut recovered = 0;
    for fail_at in 1..=total {
        // Cover post-prepare, post-pending, post-result and post-fetch fences
        // as well as the earlier checks. Each fixture keeps a named path so
        // real writer reopen detects a leaked native read lock after teardown.
        let temporary = tempfile::tempdir().unwrap();
        let path = temporary.path().join("panic.duckdb");
        {
            let mut writer = FixtureWriter::open(&path);
            writer.execute(SQL);
            writer.execute("CHECKPOINT");
        }
        let source = Arc::new(File::open(&path).unwrap());
        hold_original_read_lease(&source);
        let weak = Arc::downgrade(&source);
        let cancelled = AtomicBool::new(false);
        let base = control(&cancelled);
        let database = Database::open(source, OpenLimits::default(), &base).unwrap();
        {
            let calls = AtomicUsize::new(0);
            let fail = || {
                if calls.fetch_add(1, Ordering::SeqCst) + 1 == fail_at {
                    std::panic::panic_any(fail_at);
                }
                Ok(())
            };
            let control = OperationControl {
                deadline: base.deadline,
                cancelled: base.cancelled,
                checkpoint: Some(&fail),
            };
            let (account, retirement) = ScanAccount::new(ScanLimits::default(), ()).unwrap();
            let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut cursor = database
                    .scan(table(&database, "t"), &[0], account, &control)
                    .unwrap();
                while cursor.next_batch(&control).unwrap().is_some() {}
            }));
            let panic = caught.expect_err("every observed checkpoint must unwind");
            assert_eq!(panic.downcast_ref::<usize>(), Some(&fail_at));
            assert_eq!(database.owner.get().scans.load(Ordering::Acquire), 0);
            retirement.retire().unwrap();
        }
        // Post-call checkpoints run after releasing the gate. Their panic
        // must leave this same database usable, not merely return its quota.
        if !database.owner.get().native.is_poisoned() {
            let (mut cursor, retirement) = scan(&database, "t", &[0], ScanLimits::default(), &base);
            let batch = cursor.next_batch(&base).unwrap().unwrap();
            drop(batch);
            cursor.close().unwrap();
            retirement.retire().unwrap();
            recovered += 1;
        }
        drop(database);
        assert!(
            weak.upgrade().is_none(),
            "no original source owner may survive panic teardown"
        );
        drop(FixtureWriter::try_open(&path).unwrap());
    }
    assert!(
        recovered >= 4,
        "post-prepare/pending/result/chunk fences remain recoverable"
    );
}

#[test]
fn native_rows_keep_the_original_opened_inode_after_rename_over_and_unlink() {
    let _native_test_guard = native_fixture_guard();
    let temporary = tempfile::tempdir().unwrap();
    let path = temporary.path().join("selected.duckdb");
    let replacement = temporary.path().join("replacement.duckdb");
    let renamed = temporary.path().join("old.duckdb");
    {
        let mut writer = FixtureWriter::open(&path);
        writer.execute("CREATE TABLE t AS SELECT 7::INTEGER AS i;CHECKPOINT");
    }
    {
        let mut writer = FixtureWriter::open(&replacement);
        writer.execute("CREATE TABLE t AS SELECT 99::INTEGER AS i;CHECKPOINT");
    }
    let cancelled = AtomicBool::new(false);
    let control = control(&cancelled);
    let database = Database::open(
        Arc::new(File::open(&path).unwrap()),
        OpenLimits::default(),
        &control,
    )
    .unwrap();
    let (mut cursor, retirement) = scan(&database, "t", &[0], ScanLimits::default(), &control);
    fs::rename(&path, &renamed).unwrap();
    fs::rename(&replacement, &path).unwrap();
    fs::remove_file(&renamed).unwrap();
    let batch = cursor.next_batch(&control).unwrap().unwrap();
    assert_eq!(
        batch
            .column(0)
            .as_any()
            .downcast_ref::<arrow_array::Int32Array>()
            .unwrap()
            .value(0),
        7
    );
    drop(batch);
    cursor.close().unwrap();
    retirement.retire().unwrap();
    database.check_source(&control).unwrap();
}

#[test]
fn already_paid_empty_stream_schema_needs_no_first_fetch_and_outlives_closed_cursor() {
    let _native_test_guard = native_fixture_guard();
    with_database("CREATE TABLE empty(i INTEGER)", |database, control| {
        let (mut cursor, retirement) =
            scan(database, "empty", &[0], ScanLimits::default(), control);
        let schema = cursor.schema().unwrap();
        let same = cursor.schema().unwrap();
        assert!(Arc::ptr_eq(&schema, &same));
        drop(same);
        assert_eq!(schema.field(0).name(), "i");
        cursor.close().unwrap();
        assert!(cursor.schema().is_err());
        assert!(retirement.retire().is_err());
        drop(schema);
        retirement.retire().unwrap();
    });
}

#[test]
fn dead_stop_control_keeps_payment_but_releases_the_original_database_and_source() {
    let _native_test_guard = native_fixture_guard();
    struct Keeper(Arc<AtomicUsize>);
    impl Drop for Keeper {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    let temporary = tempfile::tempdir().unwrap();
    let path = temporary.path().join("source.duckdb");
    {
        let mut writer = FixtureWriter::open(&path);
        writer.execute("CREATE TABLE t(i INTEGER);CHECKPOINT");
    }
    let file = Arc::new(File::open(&path).unwrap());
    hold_original_read_lease(&file);
    let source = Arc::downgrade(&file);
    let cancelled = AtomicBool::new(false);
    let control = control(&cancelled);
    let database = Database::open(Arc::clone(&file), OpenLimits::default(), &control).unwrap();
    let drops = Arc::new(AtomicUsize::new(0));
    let (account, retirement) =
        ScanAccount::new(ScanLimits::default(), Keeper(Arc::clone(&drops))).unwrap();
    let mut cursor = database
        .scan(table(&database, "t"), &[0], account, &control)
        .unwrap();
    let stop = cursor.stop_handle().unwrap();
    drop(file);
    drop(database);
    assert!(source.upgrade().is_some());
    cursor.close().unwrap();
    assert!(
        source.upgrade().is_none(),
        "dead weak controls must not retain any readable source"
    );
    drop(FixtureWriter::try_open(&path).unwrap());
    assert!(retirement.retire().is_err());
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    stop.request_stop();
    drop(stop);
    retirement.retire().unwrap();
    drop(retirement);
    assert_eq!(drops.load(Ordering::SeqCst), 1);
}
