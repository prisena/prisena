use super::admission::{Cause, Control, OwnedCheck, capture_stage};
use super::*;
use crate::OcfSchemaNode;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

#[derive(Debug, PartialEq, Eq)]
enum Reason {
    Reserve(usize),
    Cancel(u32),
}
struct Ledger {
    used: AtomicU64,
    peak: AtomicU64,
}
struct Permit {
    ledger: Arc<Ledger>,
    bytes: u64,
}
impl Drop for Permit {
    fn drop(&mut self) {
        self.ledger.used.fetch_sub(self.bytes, Ordering::AcqRel);
    }
}
struct Current {
    ledger: Arc<Ledger>,
    reserves: usize,
    fail: Option<usize>,
    cancel_graph: bool,
    requests: Vec<u64>,
}
impl Control for Current {
    type Error = Reason;
    type Permit = Permit;
    fn checkpoint(&mut self) -> Result<(), Reason> {
        if self.cancel_graph && crate::schema::instrumentation::entries().0 > 0 {
            return Err(Reason::Cancel(202));
        }
        Ok(())
    }
    fn reserve_working(&mut self, bytes: u64) -> Result<Permit, Reason> {
        self.reserves += 1;
        if self.fail == Some(self.reserves) {
            return Err(Reason::Reserve(self.reserves));
        }
        self.requests.push(bytes);
        let used = self.ledger.used.fetch_add(bytes, Ordering::AcqRel) + bytes;
        self.ledger.peak.fetch_max(used, Ordering::AcqRel);
        Ok(Permit {
            ledger: Arc::clone(&self.ledger),
            bytes,
        })
    }
}
fn current() -> Current {
    Current {
        ledger: Arc::new(Ledger {
            used: AtomicU64::new(0),
            peak: AtomicU64::new(0),
        }),
        reserves: 0,
        fail: None,
        cancel_graph: false,
        requests: Vec::with_capacity(8),
    }
}
fn check() -> OwnedCheck<Reason> {
    Arc::new(|| Ok(()))
}
fn budget() -> OcfOpenBudget {
    OcfOpenBudget {
        max_source_bytes: 1024 * 1024,
        max_header_bytes: 256 * 1024,
        max_retained_bytes: 8 * 1024 * 1024,
        max_metadata_entries: 64,
        max_schema_nodes: 512,
        max_schema_depth: 32,
        max_string_bytes: 16 * 1024,
        max_blocks: 256,
        max_stored_block_bytes: 1024 * 1024,
        max_records_per_block: 4096,
        max_total_records: 4096,
    }
}
fn long(out: &mut Vec<u8>, value: i64) {
    let mut v = ((value as u64) << 1) ^ ((value >> 63) as u64);
    while v >= 128 {
        out.push(v as u8 | 128);
        v >>= 7;
    }
    out.push(v as u8);
}
fn bytes(out: &mut Vec<u8>, value: &[u8]) {
    long(out, value.len() as i64);
    out.extend_from_slice(value);
}
const EMPTY: &str = r#"{"type":"record","name":"R","fields":[]}"#;
const INT: &str = r#"{"type":"record","name":"R","fields":[{"name":"v","type":"int"}]}"#;
fn fixture(schema: &str, blocks: &[(i64, &[u8])], extra: &[(&str, &[u8])]) -> Arc<[u8]> {
    let mut out = b"Obj\x01".to_vec();
    long(&mut out, 1 + extra.len() as i64);
    bytes(&mut out, b"avro.schema");
    bytes(&mut out, schema.as_bytes());
    for (key, value) in extra {
        bytes(&mut out, key.as_bytes());
        bytes(&mut out, value);
    }
    long(&mut out, 0);
    out.extend_from_slice(b"ocf-admitted-001");
    for (count, payload) in blocks {
        long(&mut out, *count);
        bytes(&mut out, payload);
        out.extend_from_slice(b"ocf-admitted-001");
    }
    Arc::from(out)
}
#[test]
fn capture_stage_succeeds_with_prior_header_tree_graph_reservations_and_exact_arc() {
    crate::schema::instrumentation::reset();
    let source = fixture(INT, &[(2, &[2, 4])], &[]);
    let mut control = current();
    let captured = capture_stage(Arc::clone(&source), (), &budget(), &mut control, check())
        .ok()
        .unwrap();
    assert!(Arc::ptr_eq(&source, &captured.source));
    assert_eq!(captured.inspection().total_rows, 2);
    assert_eq!(crate::schema::instrumentation::entries(), (1, 1));
    assert_eq!(control.reserves, 4);
    assert_eq!(control.requests[0], 256);
    assert_eq!(
        control.requests[1] as usize,
        captured.admitted.header_permit._requested
    );
    let schema = &captured.admitted.schema_permit;
    assert_eq!(control.requests[2] as usize, schema._requested.resident);
    assert_eq!(control.requests[3] as usize, schema._requested.temporary);
    assert!(
        schema._requested.resident
            >= captured
                .inspection()
                .schema
                .iter()
                .map(|node| node.owned_bytes() + std::mem::size_of::<OcfSchemaNode>() as u64)
                .sum::<u64>() as usize
    );
    let _guards = (
        &captured.guards._wrapper,
        &captured.guards.header,
        &captured.guards.schema_retained,
        &captured.guards.schema_temporary,
        &captured.source_owner,
    );
    assert_eq!(
        control.ledger.used.load(Ordering::Acquire),
        control.requests.iter().sum::<u64>()
    );
    assert!(captured.guards.row.is_none());
    drop(captured);
    assert_eq!(control.ledger.used.load(Ordering::Acquire), 0);
}

#[test]
fn every_capture_reservation_failure_is_typed_before_tree_and_drains_all_prior_permits() {
    for fail in 1..=4 {
        crate::schema::instrumentation::reset();
        let mut control = current();
        control.fail = Some(fail);
        let result = capture_stage(
            fixture(INT, &[(1, &[2])], &[]),
            (),
            &budget(),
            &mut control,
            check(),
        );
        assert!(
            matches!(result.as_ref().err().map(|error|&error.cause),Some(Cause::Resource(Reason::Reserve(n)))if *n==fail)
        );
        assert_eq!(crate::schema::instrumentation::entries(), (0, 0));
        if fail > 1 {
            assert!(control.ledger.used.load(Ordering::Acquire) > 0);
        }
        drop(result);
        assert_eq!(control.ledger.used.load(Ordering::Acquire), 0);
    }
}

#[test]
fn metadata_payload_count_sync_and_schema_retained_limits_fail_before_tree() {
    let inputs = [
        (
            fixture(INT, &[(1, &[2])], &[("extra", b"value")]),
            OcfOpenBudget {
                max_metadata_entries: 1,
                ..budget()
            },
        ),
        (
            fixture(INT, &[(1, &[2, 4])], &[]),
            OcfOpenBudget {
                max_stored_block_bytes: 1,
                ..budget()
            },
        ),
        (
            fixture(INT, &[(2, &[2, 4])], &[]),
            OcfOpenBudget {
                max_records_per_block: 1,
                ..budget()
            },
        ),
        (
            fixture(INT, &[], &[]),
            OcfOpenBudget {
                max_retained_bytes: 100,
                ..budget()
            },
        ),
    ];
    for (body, limits) in inputs {
        crate::schema::instrumentation::reset();
        let mut control = current();
        assert!(capture_stage(body, (), &limits, &mut control, check()).is_err());
        assert_eq!(crate::schema::instrumentation::entries(), (0, 0));
        assert_eq!(control.ledger.used.load(Ordering::Acquire), 0);
    }
    let mut bad = fixture(INT, &[(1, &[2])], &[]).to_vec();
    *bad.last_mut().unwrap() ^= 1;
    crate::schema::instrumentation::reset();
    let mut control = current();
    assert!(capture_stage(Arc::from(bad), (), &budget(), &mut control, check()).is_err());
    assert_eq!(crate::schema::instrumentation::entries(), (0, 0));
    assert_eq!(control.ledger.used.load(Ordering::Acquire), 0);
}

#[test]
fn null_header_only_zero_block_compression_and_level_policies_precede_tree() {
    let mut control = current();
    crate::schema::instrumentation::reset();
    let captured = capture_stage(
        fixture(EMPTY, &[], &[]),
        (),
        &budget(),
        &mut control,
        check(),
    )
    .ok()
    .unwrap();
    assert_eq!(captured.inspection().total_rows, 0);
    drop(captured);
    assert_eq!(control.ledger.used.load(Ordering::Acquire), 0);
    for body in [
        fixture(EMPTY, &[(0, &[])], &[]),
        fixture(EMPTY, &[], &[("avro.codec", b"deflate")]),
        fixture(EMPTY, &[], &[("avro.codec.compression_level", b"")]),
        fixture(EMPTY, &[], &[("avro.codec.compression_level", b"1")]),
    ] {
        crate::schema::instrumentation::reset();
        assert!(matches!(
            capture_stage(body, (), &budget(), &mut control, check()),
            Err(error) if matches!(error.cause,Cause::Unsupported(_))
        ));
        assert_eq!(crate::schema::instrumentation::entries(), (0, 0));
        assert_eq!(control.ledger.used.load(Ordering::Acquire), 0);
    }
}

#[test]
fn typed_current_and_owned_cancellation_preserve_original_reason_even_after_tree_entry() {
    let source = fixture(INT, &[(1, &[2])], &[]);
    let mut control = current();
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&calls);
    let owned: OwnedCheck<Reason> = Arc::new(move || {
        observed.fetch_add(1, Ordering::AcqRel);
        Err(Reason::Cancel(77))
    });
    crate::schema::instrumentation::reset();
    assert!(matches!(
        capture_stage(Arc::clone(&source), (), &budget(), &mut control, owned),
        Err(error) if matches!(error.cause,Cause::Interrupted(Reason::Cancel(77)))
    ));
    assert_eq!(calls.load(Ordering::Acquire), 1);
    assert_eq!(control.reserves, 0);
    control.cancel_graph = true;
    crate::schema::instrumentation::reset();
    assert!(matches!(
        capture_stage(source, (), &budget(), &mut control, check()),
        Err(error) if matches!(error.cause,Cause::Interrupted(Reason::Cancel(202)))
    ));
    assert_eq!(crate::schema::instrumentation::entries(), (1, 1));
    assert_eq!(control.ledger.used.load(Ordering::Acquire), 0);
}

#[test]
fn cost_terms_are_explicit_and_actual_value_size_affects_array_slots() {
    let limits = budget();
    let header = super::capture_costs::header(&limits, limits.max_header_bytes as u64).unwrap();
    assert_eq!(header.all, header.buffers + header.indexes + header.errors);
    let stats =
        prisena_json::preflight(INT.as_bytes(), &prisena_json::JsonLimits::default(), || {
            Ok::<(), ()>(())
        })
        .unwrap();
    let schema = super::capture_costs::schema(stats, &limits).unwrap();
    assert_eq!(schema.graph, schema.resident);
    assert!(
        schema.temporary
            >= schema.value_tree
                + schema.named_index
                + schema.paths_and_namespace_stack
                + schema.errors
    );
    assert!(
        schema.value_tree >= 6 * stats.container_items * std::mem::size_of::<serde_json::Value>()
    );
}

#[test]
fn large_header_and_schema_errors_keep_original_prior_charge_until_consumer_drop() {
    let bad_codec = vec![0u8; 16_000];
    let bad_name = "X".repeat(16_000);
    let bad_schema =
        format!(r#"{{"type":"record","name":"R","fields":[{{"name":"v","type":"{bad_name}"}}]}}"#);
    for source in [
        fixture(EMPTY, &[], &[("avro.codec", &bad_codec)]),
        fixture(&bad_schema, &[], &[]),
    ] {
        let mut control = current();
        let ledger = Arc::clone(&control.ledger);
        crate::schema::instrumentation::reset();
        let error = match capture_stage(source, (), &budget(), &mut control, check()) {
            Ok(_) => panic!("invalid header/schema must refuse"),
            Err(error) => error,
        };
        assert!(matches!(&error.cause,Cause::Invalid(message)if message.len()>16_000));
        assert!(error._guards.header.is_some());
        let held = ledger.used.load(Ordering::Acquire);
        assert!(held > 0);
        assert_eq!(held, control.requests.iter().sum::<u64>());
        drop(control);
        assert_eq!(
            ledger.used.load(Ordering::Acquire),
            held,
            "same prior owner survives control release"
        );
        assert!(matches!(&error.cause,Cause::Invalid(message)if message.contains("Avro")));
        drop(error);
        assert_eq!(ledger.used.load(Ordering::Acquire), 0);
    }
}

#[test]
fn flat_complete_observes_all_rows_across_blocks_flushes_and_keeps_explicit_profile() {
    use arrow_array::Int32Array;
    let mut payload = Vec::new();
    for n in 0..150 {
        long(&mut payload, n);
    }
    let source = fixture(INT, &[(70, &payload[..76]), (80, &payload[76..])], &[]);
    // Split at exact varint boundary: 0..63 one byte,64..69 two =>76.
    let mut control = current();
    let mut next = 0i32;
    let mut aliases = Vec::with_capacity(3);
    let complete = super::complete_scalar::complete(
        Arc::clone(&source),
        (),
        &budget(),
        &mut control,
        check(),
        |batch, _| {
            let values = batch
                .column(0)
                .as_any()
                .downcast_ref::<Int32Array>()
                .unwrap();
            for &v in values.values() {
                assert_eq!(v, next);
                next += 1;
            }
            aliases.push(Arc::clone(batch.column(0)));
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(next, 150);
    assert_eq!(complete.observation().rows, 150);
    assert_eq!(complete.observation().batches, 3);
    assert_eq!(complete.observation().physical_eof, source.len() as u64);
    assert_eq!(
        complete.profile.family,
        super::flat_family::FamilyId::FlatDirectScalarsV1
    );
    assert_eq!(
        (complete.profile.batch_rows, complete.profile.max_rows),
        (64, 4096)
    );
    assert!(complete.profile.null_codec_only);
    assert_eq!(
        (
            complete.profile.max_source_bytes,
            complete.profile.max_value_bytes
        ),
        (1024 * 1024, 64 * 1024)
    );
    assert_eq!(
        (
            complete.profile.max_decode_values_per_block,
            complete.profile.max_batch_accounted_bytes
        ),
        (262144, 2 * 1024 * 1024)
    );
    assert_eq!(
        complete.profile.value_layout_bytes,
        std::mem::size_of::<serde_json::Value>()
    );
    assert!(complete.matches_source(&source));
    assert_eq!(complete.inspection().total_rows, 150);
    let costs = complete.costs;
    assert_eq!(
        costs.total,
        costs.serde
            + costs.codec_and_arrow_schema
            + costs.decoder_slots
            + costs.header
            + costs.block_overlap
            + costs.all_output_and_refresh
            + costs.control
            + costs.errors
    );
    assert_eq!(control.reserves, 5);
    assert_eq!(control.requests[4], costs.total as u64);
    let ledger = Arc::clone(&control.ledger);
    let held = ledger.used.load(Ordering::Acquire);
    drop(control);
    assert_eq!(
        aliases[2]
            .as_any()
            .downcast_ref::<Int32Array>()
            .unwrap()
            .value(21),
        149
    );
    assert_eq!(
        ledger.used.load(Ordering::Acquire),
        held,
        "all output aliases retain SAME prior owner via caller-held token"
    );
    drop(aliases);
    drop(complete);
    assert_eq!(ledger.used.load(Ordering::Acquire), 0);
}

#[test]
fn flat_complete_validates_zero_width_rows_and_header_only_empty() {
    for (schema, blocks, rows) in [
        (EMPTY, vec![], 0),
        (EMPTY, vec![(129, &[][..])], 129),
        (
            r#"{"type":"record","name":"R","fields":[{"name":"n","type":"null"}]}"#,
            vec![(129, &[][..])],
            129,
        ),
    ] {
        let mut control = current();
        let mut seen = 0;
        let complete = super::complete_scalar::complete(
            fixture(schema, &blocks, &[]),
            (),
            &budget(),
            &mut control,
            check(),
            |batch, _| {
                seen += batch.num_rows();
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(seen, rows);
        assert_eq!(complete.observation().rows, rows as u64);
        drop(complete);
        assert_eq!(control.ledger.used.load(Ordering::Acquire), 0);
    }
}

#[test]
fn flat_profile_covers_nullable_scalar_defaults_and_refuses_other_schema_families_before_arrow() {
    let good = [
        (
            r#"{"type":"record","name":"R","fields":[{"name":"v","type":["null","int"],"default":null}]}"#,
            &[0, 2, 2][..],
        ),
        (
            r#"{"type":"record","name":"R","fields":[{"name":"v","type":["long","null"],"default":0}]}"#,
            &[2, 0, 2][..],
        ),
    ];
    for (schema, payload) in good {
        let mut control = current();
        let c = super::complete_scalar::complete(
            fixture(schema, &[(2, payload)], &[]),
            (),
            &budget(),
            &mut control,
            check(),
            |b, _| {
                assert_eq!(b.num_rows(), 2);
                Ok(())
            },
        )
        .unwrap();
        drop(c);
    }
    for schema in [
        r#"{"type":"record","name":"R","fields":[{"name":"v","type":{"type":"fixed","name":"F","size":1048576}}]}"#,
        r#"{"type":"record","name":"R","fields":[{"name":"v","type":{"type":"array","items":"null"}}]}"#,
        r#"{"type":"record","name":"R","fields":[{"name":"v","type":["null","int"],"default":0}]}"#,
        r#"{"type":"record","name":"R","fields":[{"name":"v","type":"int","default":[0,0,0]}]}"#,
        r#"{"type":"record","name":"R","doc":"not this profile","fields":[]}"#,
    ] {
        super::complete_scalar::instrumentation::reset();
        let mut control = current();
        let e = super::complete_scalar::complete(
            fixture(schema, &[], &[]),
            (),
            &budget(),
            &mut control,
            check(),
            |_, _| Ok(()),
        )
        .err()
        .unwrap();
        assert!(matches!(e.cause, Cause::Unsupported(_)));
        assert_eq!(super::complete_scalar::instrumentation::builds(), 0);
        drop(e);
        assert_eq!(control.ledger.used.load(Ordering::Acquire), 0);
    }
}

#[test]
fn flat_row_reservation_failure_precedes_any_checked_constructor_and_error_retains_prior_permits() {
    super::complete_scalar::instrumentation::reset();
    let mut control = current();
    control.fail = Some(5);
    let e = super::complete_scalar::complete(
        fixture(INT, &[(1, &[2])], &[]),
        (),
        &budget(),
        &mut control,
        check(),
        |_, _| Ok(()),
    )
    .err()
    .unwrap();
    assert!(matches!(e.cause, Cause::Resource(Reason::Reserve(5))));
    assert_eq!(super::complete_scalar::instrumentation::builds(), 0);
    assert!(control.ledger.used.load(Ordering::Acquire) > 0);
    drop(e);
    assert_eq!(control.ledger.used.load(Ordering::Acquire), 0);
}

#[test]
fn flat_datum_errors_never_mint_and_keep_reader_error_string_charged() {
    for (schema, rows, payload) in [
        (INT, 2, &[2][..]),
        (INT, 1, &[2, 4][..]),
        (
            r#"{"type":"record","name":"R","fields":[{"name":"v","type":"boolean"}]}"#,
            1,
            &[2][..],
        ),
        (
            r#"{"type":"record","name":"R","fields":[{"name":"v","type":"string"}]}"#,
            1,
            &[2, 255][..],
        ),
        (
            r#"{"type":"record","name":"R","fields":[{"name":"v","type":["null","int"]}]}"#,
            1,
            &[4][..],
        ),
    ] {
        let mut control = current();
        let e = super::complete_scalar::complete(
            fixture(schema, &[(rows, payload)], &[]),
            (),
            &budget(),
            &mut control,
            check(),
            |_, _| Ok(()),
        )
        .err()
        .unwrap();
        assert!(matches!(&e.cause,Cause::Invalid(message)if !message.is_empty()));
        assert!(e._guards.row.is_some());
        let l = Arc::clone(&control.ledger);
        drop(control);
        assert!(l.used.load(Ordering::Acquire) > 0);
        drop(e);
        assert_eq!(l.used.load(Ordering::Acquire), 0);
    }
}

#[test]
fn flat_original_owned_callback_error_after_first_flush_is_preserved_and_charged() {
    use std::sync::atomic::AtomicBool;
    let flag = Arc::new(AtomicBool::new(false));
    let checkflag = Arc::clone(&flag);
    let owned: OwnedCheck<Reason> = Arc::new(move || {
        if checkflag.load(Ordering::Acquire) {
            Err(Reason::Cancel(899))
        } else {
            Ok(())
        }
    });
    let payload = vec![2u8; 150];
    let mut control = current();
    let mut batches = 0;
    let e = super::complete_scalar::complete(
        fixture(INT, &[(150, &payload)], &[]),
        (),
        &budget(),
        &mut control,
        owned,
        |_, _| {
            batches += 1;
            flag.store(true, Ordering::Release);
            Ok(())
        },
    )
    .err()
    .unwrap();
    assert_eq!(batches, 1);
    assert!(matches!(e.cause, Cause::Interrupted(Reason::Cancel(899))));
    assert!(e._guards.row.is_some());
    drop(e);
    assert_eq!(control.ledger.used.load(Ordering::Acquire), 0);
}

#[test]
fn flat_all_scalar_branches_preserve_bits_unicode_and_binary_across_flushes() {
    use arrow_array::{
        Array, BinaryArray, BooleanArray, Float32Array, Float64Array, Int32Array, Int64Array,
        StringArray,
    };
    let schema = r#"{"type":"record","name":"R","fields":[{"name":"n","type":"null"},{"name":"b","type":"boolean"},{"name":"i","type":"int"},{"name":"l","type":"long"},{"name":"f","type":"float"},{"name":"d","type":"double"},{"name":"s","type":"string"},{"name":"x","type":"bytes"}]}"#;
    let mut payload = Vec::new();
    for n in 0..129i64 {
        payload.push((n % 2) as u8);
        long(&mut payload, n);
        long(&mut payload, n * 10);
        payload.extend_from_slice(&0x7fc0_0001u32.to_le_bytes());
        payload.extend_from_slice(&0x8000_0000_0000_0000u64.to_le_bytes());
        bytes(&mut payload, format!("é-{n}").as_bytes());
        bytes(&mut payload, &[255, 0, n as u8]);
    }
    let mut control = current();
    let mut seen = 0i64;
    let token = super::complete_scalar::complete(
        fixture(schema, &[(129, &payload)], &[]),
        (),
        &budget(),
        &mut control,
        check(),
        |b, _| {
            assert_eq!(b.column(0).data_type(), &arrow_schema::DataType::Null);
            assert_eq!(b.column(0).len(), b.num_rows());
            // NullArray has no physical validity bitmap; its exact pinned
            // Array impl returns logical_null_count=len without allocating.
            assert_eq!(b.column(0).logical_null_count(), b.num_rows());
            let bools = b.column(1).as_any().downcast_ref::<BooleanArray>().unwrap();
            let ints = b.column(2).as_any().downcast_ref::<Int32Array>().unwrap();
            let longs = b.column(3).as_any().downcast_ref::<Int64Array>().unwrap();
            let floats = b.column(4).as_any().downcast_ref::<Float32Array>().unwrap();
            let doubles = b.column(5).as_any().downcast_ref::<Float64Array>().unwrap();
            let text = b.column(6).as_any().downcast_ref::<StringArray>().unwrap();
            let binary = b.column(7).as_any().downcast_ref::<BinaryArray>().unwrap();
            for row in 0..b.num_rows() {
                assert_eq!(bools.value(row), seen % 2 != 0);
                assert_eq!(ints.value(row), seen as i32);
                assert_eq!(longs.value(row), seen * 10);
                assert_eq!(floats.value(row).to_bits(), 0x7fc0_0001);
                assert_eq!(doubles.value(row).to_bits(), 0x8000_0000_0000_0000);
                assert_eq!(text.value(row), format!("é-{seen}"));
                assert_eq!(binary.value(row), &[255, 0, seen as u8]);
                seen += 1;
            }
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(seen, 129);
    drop(token);
    assert_eq!(control.ledger.used.load(Ordering::Acquire), 0);
}

#[test]
fn flat_maximum_nullable_family_work_is_admitted_in_one_block_and_escapes_are_explicit() {
    use arrow_array::Int32Array;
    let mut defs = Vec::new();
    for n in 0..16 {
        defs.push(format!(
            r#"{{"name":"f{n}","type":["null","int"],"default":null}}"#
        ));
    }
    let schema = format!(
        r#"{{"type":"record","name":"R","fields":[{}]}}"#,
        defs.join(",")
    );
    let mut control = current();
    let mut rows = 0;
    let token = super::complete_scalar::complete(
        fixture(&schema, &[(4096, &vec![0; 4096 * 16])], &[]),
        (),
        &budget(),
        &mut control,
        check(),
        |b, _| {
            assert_eq!(b.num_columns(), 16);
            for a in b.columns() {
                assert_eq!(a.null_count(), b.num_rows());
                let values = a.as_any().downcast_ref::<Int32Array>().unwrap();
                assert_eq!(values.value(0), 0);
            }
            rows += b.num_rows();
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(rows, 4096);
    drop(token);
    assert_eq!(control.ledger.used.load(Ordering::Acquire), 0);
    super::complete_scalar::instrumentation::reset();
    let e = super::complete_scalar::complete(
        fixture(r#"{"type":"record","name":"\u0052","fields":[]}"#, &[], &[]),
        (),
        &budget(),
        &mut control,
        check(),
        |_, _| Ok(()),
    )
    .err()
    .unwrap();
    assert!(matches!(
        e.cause,
        Cause::Unsupported("flat raw schema escapes are not in this first family")
    ));
    assert_eq!(super::complete_scalar::instrumentation::builds(), 0);
    drop(e);
}

#[test]
fn exact_source_owner_outlives_source_even_on_preconstructor_refusals() {
    struct Owner {
        source: std::sync::Weak<[u8]>,
        dropped: Arc<AtomicUsize>,
    }
    impl Drop for Owner {
        fn drop(&mut self) {
            assert_eq!(
                self.source.strong_count(),
                0,
                "covering owner cannot drop before its sole exact source Arc"
            );
            self.dropped.fetch_add(1, Ordering::AcqRel);
        }
    }
    for early in 0..3 {
        let source = fixture(INT, &[(1, &[2])], &[]);
        let dropped = Arc::new(AtomicUsize::new(0));
        let owner = Owner {
            source: Arc::downgrade(&source),
            dropped: Arc::clone(&dropped),
        };
        let mut c = current();
        let mut limits = budget();
        let owned = if early == 0 {
            Arc::new(|| Err(Reason::Cancel(31))) as OwnedCheck<Reason>
        } else {
            check()
        };
        if early == 1 {
            limits.max_header_bytes += 1;
        }
        if early == 2 {
            c.fail = Some(1);
        }
        let e = capture_stage(source, owner, &limits, &mut c, owned)
            .err()
            .unwrap();
        assert_eq!(dropped.load(Ordering::Acquire), 1);
        drop(e);
        assert_eq!(c.ledger.used.load(Ordering::Acquire), 0);
    }
}

#[test]
fn owned_liveness_is_checked_after_final_flush_before_complete_eof() {
    use std::sync::atomic::AtomicBool;
    let flag = Arc::new(AtomicBool::new(false));
    let alive = Arc::clone(&flag);
    let owned: OwnedCheck<Reason> = Arc::new(move || {
        if alive.load(Ordering::Acquire) {
            Err(Reason::Cancel(923))
        } else {
            Ok(())
        }
    });
    let mut c = current();
    let result = super::complete_scalar::complete(
        fixture(INT, &[(1, &[2])], &[]),
        (),
        &budget(),
        &mut c,
        owned,
        |_, _| {
            flag.store(true, Ordering::Release);
            Ok(())
        },
    );
    assert!(matches!(
        result.as_ref().err().map(|e| &e.cause),
        Some(Cause::Interrupted(Reason::Cancel(923)))
    ));
    drop(result);
    assert_eq!(c.ledger.used.load(Ordering::Acquire), 0);
}

#[cfg(feature = "complete-native-deflate")]
#[test]
fn native_deflate_codec_prepass_complete_consumption_limits_and_original_cancellation() {
    use super::deflate_prepass as d;
    fn stored(payload: &[u8]) -> Vec<u8> {
        let n = payload.len() as u16;
        let mut b = vec![1];
        b.extend_from_slice(&n.to_le_bytes());
        b.extend_from_slice(&(!n).to_le_bytes());
        b.extend_from_slice(payload);
        b
    }
    let payload = stored(b"native-codec-proof");
    let mut c = current();
    let proof = d::check(&payload, d::Limits::default(), &mut c, &check()).unwrap();
    assert_eq!(proof.fact.backend, d::Backend::NativeZlibRs066Aarch64);
    assert_eq!((proof.fact.stored, proof.fact.decoded), (payload.len(), 18));
    assert_eq!(
        c.ledger.used.load(Ordering::Acquire),
        d::WORKING_BYTES as u64
    );
    drop(proof);
    assert_eq!(c.ledger.used.load(Ordering::Acquire), 0);
    let proof = d::check(&[3, 0], d::Limits::default(), &mut c, &check()).unwrap();
    assert_eq!(proof.fact.decoded, 0);
    drop(proof);
    for n in 0..payload.len() {
        let err = d::check(&payload[..n], d::Limits::default(), &mut c, &check())
            .err()
            .unwrap();
        assert!(matches!(err.cause, Cause::Invalid(_)));
        drop(err);
    }
    for suffix in [&[0][..], &[3, 0], &[255; 64]] {
        let mut bad = payload.clone();
        bad.extend_from_slice(suffix);
        let e = d::check(&bad, d::Limits::default(), &mut c, &check())
            .err()
            .unwrap();
        assert!(matches!(e.cause, Cause::Invalid(_)));
        drop(e);
    }
    let e = d::check(
        &payload,
        d::Limits {
            max_output: 17,
            max_calls: 8192,
        },
        &mut c,
        &check(),
    )
    .err()
    .unwrap();
    assert!(matches!(
        e.cause,
        Cause::Unsupported("Deflate decoded byte ceiling")
    ));
    drop(e);
    d::instrumentation::reset();
    let mut c = current();
    c.fail = Some(1);
    let e = d::check(&payload, d::Limits::default(), &mut c, &check())
        .err()
        .unwrap();
    assert!(matches!(e.cause, Cause::Resource(Reason::Reserve(1))));
    assert_eq!(d::instrumentation::builds(), 0);
    drop(e);
    let mut c = current();
    let alive: OwnedCheck<Reason> = Arc::new(|| Err(Reason::Cancel(765)));
    let e = d::check(&payload, d::Limits::default(), &mut c, &alive)
        .err()
        .unwrap();
    assert!(matches!(e.cause, Cause::Interrupted(Reason::Cancel(765))));
    assert_eq!(d::instrumentation::builds(), 0);
    drop(e);
    assert_eq!(c.ledger.used.load(Ordering::Acquire), 0);
}

#[cfg(feature = "complete-native-deflate")]
#[test]
fn native_deflate_handles_chunked_fixed_dynamic_stored_empty_blocks_and_typed_interruptions() {
    use super::deflate_prepass as d;
    for (name, decoded) in [
        ("fixed", 210000),
        ("dynamic", 524288),
        ("stored", 131072),
        ("many-empty", 0),
    ] {
        let payload = deflate_fixture(name).to_vec();
        let mut c = current();
        let proof = d::check(&payload, d::Limits::default(), &mut c, &check()).unwrap();
        assert_eq!(
            (proof.fact.stored, proof.fact.decoded),
            (payload.len(), decoded)
        );
        assert!(proof.fact.calls > 0);
        drop(proof);
        assert_eq!(c.ledger.used.load(Ordering::Acquire), 0);
        for n in [0, 1, payload.len() / 2, payload.len() - 1] {
            let e = d::check(&payload[..n], d::Limits::default(), &mut c, &check())
                .err()
                .unwrap();
            assert!(matches!(e.cause, Cause::Invalid(_)));
            drop(e);
        }
        if decoded > 0 {
            let e = d::check(
                &payload,
                d::Limits {
                    max_output: decoded - 1,
                    max_calls: 8192,
                },
                &mut c,
                &check(),
            )
            .err()
            .unwrap();
            assert!(matches!(
                e.cause,
                Cause::Unsupported("Deflate decoded byte ceiling")
            ));
            drop(e);
        }
    }
    struct Interrupt {
        inner: Current,
        calls: usize,
        at: usize,
    }
    impl Control for Interrupt {
        type Error = Reason;
        type Permit = Permit;
        fn checkpoint(&mut self) -> Result<(), Reason> {
            self.calls += 1;
            if self.calls == self.at {
                Err(Reason::Cancel(478))
            } else {
                Ok(())
            }
        }
        fn reserve_working(&mut self, n: u64) -> Result<Permit, Reason> {
            self.inner.reserve_working(n)
        }
    }
    let mut baseline = Interrupt {
        inner: current(),
        calls: 0,
        at: usize::MAX,
    };
    let token = d::check(&[3, 0], d::Limits::default(), &mut baseline, &check()).unwrap();
    let boundaries = baseline.calls;
    drop(token);
    assert!(boundaries >= 5);
    for at in 1..=boundaries {
        let mut c = Interrupt {
            inner: current(),
            calls: 0,
            at,
        };
        let e = d::check(&[3, 0], d::Limits::default(), &mut c, &check())
            .err()
            .unwrap();
        assert!(matches!(e.cause, Cause::Interrupted(Reason::Cancel(478))));
        let ledger = Arc::clone(&c.inner.ledger);
        let held = ledger.used.load(Ordering::Acquire);
        drop(c);
        assert_eq!(ledger.used.load(Ordering::Acquire), held);
        drop(e);
        assert_eq!(ledger.used.load(Ordering::Acquire), 0);
    }
    let bytes = deflate_fixture("dynamic").to_vec();
    let mut c = current();
    let e = d::check(
        &bytes,
        d::Limits {
            max_output: 1024 * 1024,
            max_calls: 1,
        },
        &mut c,
        &check(),
    )
    .err()
    .unwrap();
    assert!(matches!(
        e.cause,
        Cause::Unsupported("Deflate prepass call ceiling")
    ));
    drop(e);
    assert_eq!(c.ledger.used.load(Ordering::Acquire), 0);
}

#[cfg(feature = "complete-native-deflate")]
#[test]
fn native_deflate_zero_width_full_rows_keep_decode_work_floor_and_aggregate_before_tree() {
    let mut c = current();
    let mut seen = 0;
    let source = fixture(EMPTY, &[(4096, &[3, 0])], &[("avro.codec", b"deflate")]);
    let token = super::complete_metadata::complete_native(
        Arc::clone(&source),
        (),
        &budget(),
        &mut c,
        check(),
        |_, _| Ok(()),
        |b, _| {
            assert_eq!(b.num_columns(), 0);
            seen += b.num_rows();
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(seen, 4096);
    assert_eq!(token.observation().rows, 4096);
    assert_eq!(token.observation().physical_eof, source.len() as u64);
    assert!(matches!(
        token.profile.compression,
        super::complete_metadata::CompressionProfile::NativeZlibRsDeflateV1 {
            blocks: 1,
            total_decoded: 0,
            ..
        }
    ));
    drop(token);
    assert_eq!(c.ledger.used.load(Ordering::Acquire), 0);
    let payload = deflate_fixture("dynamic").to_vec();
    let blocks = [(1, payload.as_slice()); 9];
    let source = fixture(INT, &blocks, &[("avro.codec", b"deflate")]);
    crate::schema::instrumentation::reset();
    super::record_scan::instrumentation::reset();
    let e = super::complete_metadata::complete_native(
        source,
        (),
        &budget(),
        &mut c,
        check(),
        |_, _| Ok(()),
        |_, _| Ok(()),
    )
    .err()
    .unwrap();
    assert!(matches!(
        e.cause,
        Cause::Unsupported("Deflate decoded byte ceiling")
    ));
    assert_eq!(crate::schema::instrumentation::entries(), (0, 0));
    assert_eq!(super::record_scan::instrumentation::builds(), 0);
    drop(e);
    assert_eq!(c.ledger.used.load(Ordering::Acquire), 0);
}

#[test]
fn cancellation_armed_by_schema_reservation_refuses_before_value_constructor() {
    use std::sync::atomic::AtomicBool;
    struct Arm {
        inner: Current,
        flag: Arc<AtomicBool>,
    }
    impl Control for Arm {
        type Error = Reason;
        type Permit = Permit;
        fn checkpoint(&mut self) -> Result<(), Reason> {
            Ok(())
        }
        fn reserve_working(&mut self, n: u64) -> Result<Permit, Reason> {
            let p = self.inner.reserve_working(n)?;
            if self.inner.reserves == 4 {
                self.flag.store(true, Ordering::Release);
            }
            Ok(p)
        }
    }
    let flag = Arc::new(AtomicBool::new(false));
    let alive = Arc::clone(&flag);
    let owned: OwnedCheck<Reason> = Arc::new(move || {
        if alive.load(Ordering::Acquire) {
            Err(Reason::Cancel(938))
        } else {
            Ok(())
        }
    });
    let mut c = Arm {
        inner: current(),
        flag,
    };
    crate::schema::instrumentation::reset();
    let e = capture_stage(
        fixture(INT, &[(1, &[2])], &[]),
        (),
        &budget(),
        &mut c,
        owned,
    )
    .err()
    .unwrap();
    assert!(matches!(e.cause, Cause::Interrupted(Reason::Cancel(938))));
    assert_eq!(
        crate::schema::instrumentation::entries(),
        (0, 0),
        "the final reservation is not a constructor liveness check"
    );
    drop(e);
    assert_eq!(c.inner.ledger.used.load(Ordering::Acquire), 0);
}

#[test]
fn mutable_cancel_armed_by_row_reservation_refuses_before_reader_factory() {
    struct Arm {
        inner: Current,
        armed: bool,
    }
    impl Control for Arm {
        type Error = Reason;
        type Permit = Permit;
        fn checkpoint(&mut self) -> Result<(), Reason> {
            if self.armed {
                Err(Reason::Cancel(939))
            } else {
                Ok(())
            }
        }
        fn reserve_working(&mut self, n: u64) -> Result<Permit, Reason> {
            let p = self.inner.reserve_working(n)?;
            if self.inner.reserves == 5 {
                self.armed = true;
            }
            Ok(p)
        }
    }
    let mut c = Arm {
        inner: current(),
        armed: false,
    };
    super::record_scan::instrumentation::reset();
    let e = super::complete_metadata::complete(
        fixture(INT, &[(1, &[2])], &[]),
        (),
        &budget(),
        &mut c,
        check(),
        |_, _| Ok(()),
        |_, _| Ok(()),
    )
    .err()
    .unwrap();
    assert!(matches!(e.cause, Cause::Interrupted(Reason::Cancel(939))));
    assert_eq!(
        super::record_scan::instrumentation::builds(),
        0,
        "row reservation cannot substitute for producer liveness check"
    );
    drop(e);
    assert_eq!(c.inner.ledger.used.load(Ordering::Acquire), 0);
}

#[test]
fn both_private_family_preflights_preserve_original_interruptions_before_second_value_tree() {
    let mut c = current();
    let captured = capture_stage(
        fixture(INT, &[(1, &[2])], &[]),
        (),
        &budget(),
        &mut c,
        check(),
    )
    .unwrap();
    let flat = super::flat_family::validate(captured.inspection(), || {
        Err(Cause::Interrupted(Reason::Cancel(940)))
    })
    .err()
    .unwrap();
    assert!(matches!(flat, Cause::Interrupted(Reason::Cancel(940))));
    let metadata = super::metadata_family::validate(captured.inspection(), || {
        Err(Cause::Interrupted(Reason::Cancel(941)))
    })
    .err()
    .unwrap();
    assert!(matches!(metadata, Cause::Interrupted(Reason::Cancel(941))));
    assert!(c.ledger.used.load(Ordering::Acquire) > 0);
    drop(captured);
    assert_eq!(c.ledger.used.load(Ordering::Acquire), 0);
}

#[cfg(feature = "complete-native-deflate")]
fn deflate_fixture(name: &str) -> &'static [u8] {
    match name {
        "fixed" => include_bytes!("tests/fixtures/fixed.deflate"),
        "dynamic" => include_bytes!("tests/fixtures/dynamic.deflate"),
        "stored" => include_bytes!("tests/fixtures/stored.deflate"),
        "many-empty" => include_bytes!("tests/fixtures/many-empty.deflate"),
        _ => panic!("unknown trusted fixture"),
    }
}

#[test]
fn public_nested_complete_keeps_aliases_and_permits_until_caller_release() {
    use arrow_array::{
        Array, Decimal256Array, FixedSizeBinaryArray, ListArray, MapArray, StructArray,
    };
    let payload = nested_fixture::nested_payload(false, false);
    let source = fixture(nested_fixture::NESTED_METADATA, &[(1, &payload)], &[]);
    let mut c = current();
    let ledger = Arc::clone(&c.ledger);
    let alias_slots = 2usize;
    let alias_owner = c
        .reserve_working((alias_slots * std::mem::size_of::<arrow_array::ArrayRef>()) as u64)
        .unwrap();
    let mut aliases = Vec::with_capacity(alias_slots);
    let token = check_complete(
        Arc::clone(&source),
        (),
        CompleteCodec::Null,
        &mut c,
        check(),
        |_, _| Ok(()),
        |b, _| {
            let child = b.column(1).as_any().downcast_ref::<StructArray>().unwrap();
            assert_eq!(
                child
                    .column(0)
                    .as_any()
                    .downcast_ref::<StructArray>()
                    .unwrap()
                    .len(),
                1
            );
            let pairs = child
                .column(1)
                .as_any()
                .downcast_ref::<ListArray>()
                .unwrap();
            assert_eq!(pairs.value_length(0), 2);
            let tags = child.column(2).as_any().downcast_ref::<MapArray>().unwrap();
            assert_eq!(tags.value_length(0), 2);
            assert_eq!(tags.values().null_count(), 1);
            assert_eq!(
                child
                    .column(3)
                    .as_any()
                    .downcast_ref::<FixedSizeBinaryArray>()
                    .unwrap()
                    .value(0),
                b"ABCD"
            );
            assert_eq!(
                child
                    .column(5)
                    .as_any()
                    .downcast_ref::<Decimal256Array>()
                    .unwrap()
                    .value(0)
                    .to_le_bytes()[0],
                1
            );
            for column in b.columns() {
                aliases.push(Arc::clone(column));
            }
            Ok(())
        },
    )
    .unwrap();
    assert!(token.matches_source(&source));
    assert_eq!(token.observation().rows, 1);
    assert_eq!(token.observation().physical_eof, source.len() as u64);
    assert_eq!(
        token.profile().family,
        CompleteSchemaFamily::AcyclicNullableMetadataV1
    );
    assert!(token.working_costs().total > 0);
    let held = ledger.used.load(Ordering::Acquire);
    assert!(held > 0);
    drop(c);
    assert_eq!(ledger.used.load(Ordering::Acquire), held);
    let child = aliases[1].as_any().downcast_ref::<StructArray>().unwrap();
    assert_eq!(
        child
            .column(4)
            .as_any()
            .downcast_ref::<FixedSizeBinaryArray>()
            .unwrap()
            .value(0),
        b"EFGH"
    );
    drop(aliases);
    drop(alias_owner);
    drop(token);
    assert_eq!(ledger.used.load(Ordering::Acquire), 0);
}
#[test]
fn public_failure_keeps_prior_owner_through_borrowed_cause_inspection() {
    let payload = nested_fixture::nested_payload(false, true);
    let mut c = current();
    let ledger = Arc::clone(&c.ledger);
    let error = check_complete(
        fixture(nested_fixture::NESTED_METADATA, &[(1, &payload)], &[]),
        (),
        CompleteCodec::Null,
        &mut c,
        check(),
        |_, _| Ok(()),
        |_, _| Ok(()),
    )
    .err()
    .unwrap();
    assert!(matches!(error.cause(), CompleteCause::Invalid(_)));
    let held = ledger.used.load(Ordering::Acquire);
    drop(c);
    assert!(held > 0);
    assert_eq!(ledger.used.load(Ordering::Acquire), held);
    drop(error);
    assert_eq!(ledger.used.load(Ordering::Acquire), 0);
}
#[path = "tests/nested_fixture.rs"]
mod nested_fixture;

#[test]
fn public_error_source_downcasts_original_typed_cause_and_keeps_prior_until_last_drop() {
    use std::fmt;
    struct Original {
        code: u32,
        ledger: Arc<Ledger>,
        drops: Arc<AtomicUsize>,
    }
    impl fmt::Debug for Original {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "Original({})", self.code)
        }
    }
    impl fmt::Display for Original {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "original typed failure {}", self.code)
        }
    }
    impl std::error::Error for Original {}
    impl Drop for Original {
        fn drop(&mut self) {
            assert!(
                self.ledger.used.load(Ordering::Acquire) > 0,
                "typed cause must drop before its prior guards"
            );
            self.drops.fetch_add(1, Ordering::AcqRel);
        }
    }
    struct Failing {
        inner: Current,
        interrupt: bool,
        armed: bool,
        drops: Arc<AtomicUsize>,
    }
    impl Failing {
        fn error(&self) -> Original {
            Original {
                code: if self.interrupt { 701 } else { 702 },
                ledger: Arc::clone(&self.inner.ledger),
                drops: Arc::clone(&self.drops),
            }
        }
    }
    impl Control for Failing {
        type Error = Original;
        type Permit = Permit;
        fn checkpoint(&mut self) -> Result<(), Original> {
            if self.armed {
                Err(self.error())
            } else {
                Ok(())
            }
        }
        fn reserve_working(&mut self, n: u64) -> Result<Permit, Original> {
            if !self.interrupt && self.inner.reserves == 4 {
                return Err(self.error());
            }
            let p = self
                .inner
                .reserve_working(n)
                .expect("trusted test ledger does not refuse");
            if self.interrupt && self.inner.reserves == 4 {
                self.armed = true;
            }
            Ok(p)
        }
    }
    for interrupt in [true, false] {
        let drops = Arc::new(AtomicUsize::new(0));
        let mut c = Failing {
            inner: current(),
            interrupt,
            armed: false,
            drops: Arc::clone(&drops),
        };
        let ledger = Arc::clone(&c.inner.ledger);
        let owned: OwnedCheck<Original> = Arc::new(|| Ok(()));
        let failure = check_complete(
            fixture(INT, &[(1, &[2])], &[]),
            (),
            CompleteCodec::Null,
            &mut c,
            owned,
            |_, _| Ok(()),
            |_, _| Ok(()),
        )
        .err()
        .unwrap();
        let original = std::error::Error::source(&failure)
            .unwrap()
            .downcast_ref::<Original>()
            .unwrap();
        assert_eq!(original.code, if interrupt { 701 } else { 702 });
        assert!(
            matches!(failure.cause(),CompleteCause::Interrupted(_)if interrupt)
                || matches!(failure.cause(),CompleteCause::Resource(_)if !interrupt)
        );
        let held = ledger.used.load(Ordering::Acquire);
        assert!(held > 0);
        drop(c);
        assert_eq!(ledger.used.load(Ordering::Acquire), held);
        assert_eq!(drops.load(Ordering::Acquire), 0);
        assert!(
            std::error::Error::source(&failure)
                .unwrap()
                .downcast_ref::<Original>()
                .is_some()
        );
        drop(failure);
        assert_eq!(drops.load(Ordering::Acquire), 1);
        assert_eq!(ledger.used.load(Ordering::Acquire), 0);
    }
    for body in [
        fixture(EMPTY, &[(0, &[])], &[]),
        Arc::<[u8]>::from(&b"bad"[..]),
    ] {
        let drops = Arc::new(AtomicUsize::new(0));
        let mut c = Failing {
            inner: current(),
            interrupt: false,
            armed: false,
            drops: Arc::clone(&drops),
        };
        let owned: OwnedCheck<Original> = Arc::new(|| Ok(()));
        let failure = check_complete(
            body,
            (),
            CompleteCodec::Null,
            &mut c,
            owned,
            |_, _| Ok(()),
            |_, _| Ok(()),
        )
        .err()
        .unwrap();
        assert!(matches!(
            failure.cause(),
            CompleteCause::Unsupported(_) | CompleteCause::Invalid(_)
        ));
        assert!(std::error::Error::source(&failure).is_none());
        drop(failure);
        assert_eq!(c.inner.ledger.used.load(Ordering::Acquire), 0);
        assert_eq!(drops.load(Ordering::Acquire), 0);
    }
}

#[test]
fn representation_key_refusal_uses_the_shared_complete_capture_route_before_schema_payment() {
    for schema in [
        r#"{"type":"record","name":"R","fields":[],"opaque":{"$serde_json::private::RawValue":"{}"}}"#,
        r#"{"type":"record","name":"R","fields":[],"opaque":{"\u0024serde_json::private::Number":"0"}}"#,
    ] {
        crate::schema::instrumentation::reset();
        let mut control = current();
        let ledger = Arc::clone(&control.ledger);
        let failure = capture_stage(
            fixture(schema, &[], &[]),
            (),
            &budget(),
            &mut control,
            check(),
        )
        .err()
        .unwrap();
        assert!(matches!(&failure.cause, Cause::Invalid(message)
            if message.starts_with("Avro schema JSON object key rejected by caller policy at byte ")));
        assert_eq!(crate::schema::instrumentation::entries(), (0, 0));
        assert_eq!(
            control.reserves, 2,
            "only wrapper/Header payment precedes shared JSON preflight"
        );
        assert!(ledger.used.load(Ordering::Acquire) > 0);
        drop(control);
        assert!(ledger.used.load(Ordering::Acquire) > 0);
        drop(failure);
        assert_eq!(ledger.used.load(Ordering::Acquire), 0);
    }
}

#[test]
fn representation_key_complete_preflight_checkpoints_preserve_original_typed_reason() {
    struct Typed {
        inner: Current,
        calls: usize,
        fail_at: Option<usize>,
        original: Arc<Reason>,
    }
    impl Control for Typed {
        type Error = Arc<Reason>;
        type Permit = Permit;
        fn checkpoint(&mut self) -> Result<(), Self::Error> {
            self.calls += 1;
            if self.fail_at == Some(self.calls) {
                Err(Arc::clone(&self.original))
            } else {
                Ok(())
            }
        }
        fn reserve_working(&mut self, n: u64) -> Result<Permit, Self::Error> {
            self.inner.reserve_working(n).map_err(Arc::new)
        }
    }
    let schema = r#"{"type":"record","name":"R","fields":[],"opaque":{"$serde_json::private::RawValue":"{}"}}"#;
    let source = fixture(schema, &[], &[]);
    let original = Arc::new(Reason::Cancel(977));
    let mut baseline = Typed {
        inner: current(),
        calls: 0,
        fail_at: None,
        original: Arc::clone(&original),
    };
    let rejected = capture_stage(
        Arc::clone(&source),
        (),
        &budget(),
        &mut baseline,
        Arc::new(|| Ok(())),
    )
    .err()
    .unwrap();
    assert!(
        matches!(&rejected.cause, Cause::Invalid(message) if message.contains("key rejected by caller policy"))
    );
    let calls = baseline.calls;
    drop(rejected);
    for fail_at in 1..=calls {
        let mut control = Typed {
            inner: current(),
            calls: 0,
            fail_at: Some(fail_at),
            original: Arc::clone(&original),
        };
        let ledger = Arc::clone(&control.inner.ledger);
        let error = capture_stage(
            Arc::clone(&source),
            (),
            &budget(),
            &mut control,
            Arc::new(|| Ok(())),
        )
        .err()
        .unwrap();
        assert!(matches!(&error.cause, Cause::Interrupted(got) if Arc::ptr_eq(got, &original)));
        assert_eq!(control.calls, fail_at);
        drop(error);
        assert_eq!(ledger.used.load(Ordering::Acquire), 0);
    }
}

#[test]
fn exact_source_header_payment_keeps_fixed_indexes_errors_and_real_boundary_captures() {
    let limits = budget();
    let full = super::capture_costs::header(&limits, limits.max_header_bytes as u64).unwrap();
    for length in [0, 1, 3, 4, 5, 20, 21, 70 * 1024, 256 * 1024, 256 * 1024 + 1] {
        let q = super::capture_costs::header(&limits, length as u64).unwrap();
        let h = length.min(limits.max_header_bytes);
        assert_eq!(q.buffers, 6 * h);
        assert_eq!(full.indexes - q.indexes, limits.max_header_bytes - h);
        assert!(
            q.errors >= 768,
            "fixed error minimum is an independent family"
        );
        assert_eq!(q.all, q.buffers + q.indexes + q.errors);
        // The capture byte buffers all use reserve_exact. Unlike amortized
        // push, it must not silently acquire the minimum8-byte Vec capacity.
        for count in [0, 1.min(h), 4.min(h), h] {
            let mut bytes = Vec::<u8>::new();
            bytes.try_reserve_exact(count).unwrap();
            assert!(bytes.capacity() <= h);
        }
    }
    for length in 0..=21 {
        let mut bytes = b"Obj\x01"[..length.min(4)].to_vec();
        if length >= 5 {
            bytes.push(0); // no metadata; default null codec is reached at21
            bytes.resize(length, 0);
        }
        let source: Arc<[u8]> = Arc::from(bytes);
        let mut control = current();
        let error = capture_stage(Arc::clone(&source), (), &limits, &mut control, check())
            .err()
            .expect("short/missing-schema source remains invalid");
        assert!(matches!(&error.cause, Cause::Invalid(_)));
        let q = super::capture_costs::header(&limits, source.len() as u64).unwrap();
        assert_eq!(control.requests[1] as usize, q.all);
        let ledger = Arc::clone(&control.ledger);
        let held = ledger.used.load(Ordering::Acquire);
        drop(control);
        assert_eq!(ledger.used.load(Ordering::Acquire), held);
        drop(error);
        assert_eq!(ledger.used.load(Ordering::Acquire), 0);
    }
    for target in [
        70 * 1024,
        limits.max_header_bytes,
        limits.max_header_bytes + 1,
    ] {
        let mut padding = vec![b'p'; target];
        let source = loop {
            let source = fixture(EMPTY, &[], &[("padding", &padding)]);
            if source.len() <= target {
                assert_eq!(source.len(), target);
                break source;
            }
            padding.truncate(padding.len() - (source.len() - target));
        };
        let mut control = current();
        let captured = capture_stage(Arc::clone(&source), (), &limits, &mut control, check());
        assert_eq!(captured.is_ok(), target <= limits.max_header_bytes);
        assert_eq!(
            control.requests[1] as usize,
            super::capture_costs::header(&limits, source.len() as u64)
                .unwrap()
                .all
        );
        drop(captured);
        assert_eq!(control.ledger.used.load(Ordering::Acquire), 0);
    }
}

#[test]
fn exact_source_header_payment_refuses_one_less_before_any_capture_and_keeps_original_error() {
    struct HeaderLimit {
        inner: Current,
        allowance: u64,
    }
    impl Control for HeaderLimit {
        type Error = Reason;
        type Permit = Permit;
        fn checkpoint(&mut self) -> Result<(), Reason> {
            self.inner.checkpoint()
        }
        fn reserve_working(&mut self, bytes: u64) -> Result<Permit, Reason> {
            if self.inner.reserves == 1 && bytes > self.allowance {
                self.inner.reserves += 1;
                return Err(Reason::Reserve(2));
            }
            self.inner.reserve_working(bytes)
        }
    }
    let source = fixture(INT, &[(2, &[2, 4])], &[]);
    let q = super::capture_costs::header(&budget(), source.len() as u64)
        .unwrap()
        .all as u64;
    for allowance in [q - 1, q] {
        let mut control = HeaderLimit {
            inner: current(),
            allowance,
        };
        let ledger = Arc::clone(&control.inner.ledger);
        crate::schema::instrumentation::reset();
        let captured = capture_stage(Arc::clone(&source), (), &budget(), &mut control, check());
        if allowance < q {
            let error = captured
                .err()
                .expect("one less must refuse the real Header reservation");
            assert!(matches!(&error.cause, Cause::Resource(Reason::Reserve(2))));
            assert_eq!(crate::schema::instrumentation::entries(), (0, 0));
            assert_eq!(control.inner.requests, vec![256]);
            assert_eq!(ledger.used.load(Ordering::Acquire), 256);
            drop(control);
            assert_eq!(ledger.used.load(Ordering::Acquire), 256);
            drop(error);
        } else {
            let captured = captured.expect("exact prior Header payment admits real capture");
            assert_eq!(captured.admitted.header_permit._requested as u64, q);
            assert_eq!(control.inner.requests[1], q);
            drop(captured);
        }
        assert_eq!(ledger.used.load(Ordering::Acquire), 0);
    }
}

#[test]
fn exact_source_header_payment_preserves_eof_and_short_unicode_codec_error_bounds() {
    let limits = budget();
    let mut beyond_eof = b"Obj\x01".to_vec();
    long(&mut beyond_eof, 1);
    bytes(&mut beyond_eof, b"avro.schema");
    long(&mut beyond_eof, 200); // declared bytes are not present in the exact Arc
    let mut sources = vec![Arc::<[u8]>::from(beyond_eof)];
    for codec in ["\0", "\u{007f}", "\u{0080}", "é", "\\\""] {
        sources.push(fixture(EMPTY, &[], &[("avro.codec", codec.as_bytes())]));
    }
    for source in sources {
        crate::schema::instrumentation::reset();
        let mut control = current();
        let error = capture_stage(Arc::clone(&source), (), &limits, &mut control, check())
            .err()
            .expect("truncated extent or unknown codec remains invalid");
        let message = match &error.cause {
            Cause::Invalid(message) => message,
            other => panic!("original invalid-input classification required: {other:?}"),
        };
        let q = super::capture_costs::header(&limits, source.len() as u64).unwrap();
        assert_eq!(control.requests[1] as usize, q.all);
        assert_eq!(crate::schema::instrumentation::entries(), (0, 0));
        assert!(message.len() <= 6 * source.len() + 256);
        assert!(message.capacity() <= q.errors);
        let ledger = Arc::clone(&control.ledger);
        drop(control);
        assert!(ledger.used.load(Ordering::Acquire) > 0);
        drop(error);
        assert_eq!(ledger.used.load(Ordering::Acquire), 0);
    }
}

// The same prior temporary payment covers capture AND the second semantic
// Value validation. These controls observe actual synchronous checkpoints,
// not a mirrored parser or a replacement account.
struct MetadataPhaseControl {
    inner: Current,
    after_graph_checks: usize,
    stop_at: Option<usize>,
    header_seen: bool,
    limit: u64,
}
impl MetadataPhaseControl {
    fn new(stop_at: Option<usize>, limit: u64) -> Self {
        Self {
            inner: current(),
            after_graph_checks: 0,
            stop_at,
            header_seen: false,
            limit,
        }
    }
    fn at_header(&mut self) {
        assert!(!self.header_seen);
        assert_eq!(self.inner.reserves, 4);
        assert!(self.after_graph_checks > 0);
        assert!(self.inner.requests[3] > 0);
        assert_eq!(
            self.inner.ledger.used.load(Ordering::Acquire),
            self.inner.requests.iter().sum::<u64>() - self.inner.requests[3],
            "only the original Schema temporary payment retires before Header"
        );
        self.header_seen = true;
    }
}
impl Control for MetadataPhaseControl {
    type Error = Reason;
    type Permit = Permit;
    fn checkpoint(&mut self) -> Result<(), Reason> {
        self.inner.checkpoint()?;
        if self.inner.reserves == 4
            && crate::schema::instrumentation::entries() == (1, 1)
            && !self.header_seen
        {
            assert_eq!(
                self.inner.ledger.used.load(Ordering::Acquire),
                self.inner.requests.iter().sum::<u64>(),
                "capture/second-Value checkpoints still hold the SAME original temporary permit"
            );
            self.after_graph_checks += 1;
            if self.stop_at == Some(self.after_graph_checks) {
                return Err(Reason::Cancel(700));
            }
        }
        Ok(())
    }
    fn reserve_working(&mut self, bytes: u64) -> Result<Permit, Reason> {
        let used = self.inner.ledger.used.load(Ordering::Acquire);
        if used
            .checked_add(bytes)
            .is_none_or(|total| total > self.limit)
        {
            self.inner.reserves += 1;
            return Err(Reason::Reserve(self.inner.reserves));
        }
        self.inner.reserve_working(bytes)
    }
}

#[test]
fn metadata_temp_retires_after_both_value_phases_but_all_interrupted_checkpoints_keep_original_owner()
 {
    use arrow_array::Int32Array;
    let source = fixture(INT, &[(2, &[2, 4])], &[]);
    crate::schema::instrumentation::reset();
    let mut control = MetadataPhaseControl::new(None, u64::MAX);
    // This is trusted caller-owned alias-container storage, created before
    // validation. The returned Complete token covers the actual Arrow aliases.
    let mut aliases = Vec::with_capacity(1);
    let complete = check_complete(
        Arc::clone(&source),
        (),
        CompleteCodec::Null,
        &mut control,
        check(),
        |_, control| {
            control.at_header();
            Ok(())
        },
        |batch, _| {
            aliases.push(Arc::clone(batch.column(0)));
            Ok(())
        },
    )
    .unwrap();
    assert!(control.header_seen);
    assert_eq!(complete.observation().rows, 2);
    let checkpoints = control.after_graph_checks;
    let ledger = Arc::clone(&control.inner.ledger);
    let held = ledger.used.load(Ordering::Acquire);
    assert_eq!(
        held,
        control.inner.requests.iter().sum::<u64>() - control.inner.requests[3]
    );
    drop(control);
    let values = aliases[0].as_any().downcast_ref::<Int32Array>().unwrap();
    assert_eq!((values.value(0), values.value(1)), (1, 2));
    assert_eq!(ledger.used.load(Ordering::Acquire), held);
    drop(aliases);
    drop(complete);
    assert_eq!(ledger.used.load(Ordering::Acquire), 0);

    // Every actual checkpoint from graph construction through second Value
    // validation precedes retirement. Inject each original typed interruption
    // once: no caller Header/reader may run, and the owning error keeps payment.
    for stop_at in 1..=checkpoints {
        crate::schema::instrumentation::reset();
        let mut control = MetadataPhaseControl::new(Some(stop_at), u64::MAX);
        let error = check_complete(
            Arc::clone(&source),
            (),
            CompleteCodec::Null,
            &mut control,
            check(),
            |_, _| panic!("interrupted validation must not enter the caller Header"),
            |_, _| panic!("interrupted validation must not enter a reader"),
        )
        .unwrap_err();
        assert!(matches!(
            error.cause(),
            CompleteCause::Interrupted(Reason::Cancel(700))
        ));
        assert!(!control.header_seen);
        let ledger = Arc::clone(&control.inner.ledger);
        let held = ledger.used.load(Ordering::Acquire);
        assert_eq!(held, control.inner.requests.iter().sum::<u64>());
        assert!(held > 0);
        drop(control);
        assert_eq!(ledger.used.load(Ordering::Acquire), held);
        drop(error);
        assert_eq!(ledger.used.load(Ordering::Acquire), 0);
    }
}

#[test]
fn metadata_reader_q_and_one_less_use_retired_temporary_without_borrowing_live_families() {
    let source = fixture(INT, &[(2, &[2, 4])], &[]);
    crate::schema::instrumentation::reset();
    let mut baseline = MetadataPhaseControl::new(None, u64::MAX);
    let complete = check_complete(
        Arc::clone(&source),
        (),
        CompleteCodec::Null,
        &mut baseline,
        check(),
        |_, control| {
            control.at_header();
            Ok(())
        },
        |_, _| Ok(()),
    )
    .unwrap();
    assert_eq!(baseline.inner.reserves, 5);
    let q = baseline.inner.ledger.peak.load(Ordering::Acquire);
    assert_eq!(
        q,
        baseline.inner.requests.iter().sum::<u64>() - baseline.inner.requests[3]
    );
    assert!(q > baseline.inner.requests[..4].iter().sum::<u64>());
    let ledger = Arc::clone(&baseline.inner.ledger);
    drop(complete);
    assert_eq!(ledger.used.load(Ordering::Acquire), 0);
    drop(baseline);
    for limit in [q - 1, q] {
        crate::schema::instrumentation::reset();
        let mut control = MetadataPhaseControl::new(None, limit);
        let mut visited = false;
        let result = check_complete(
            Arc::clone(&source),
            (),
            CompleteCodec::Null,
            &mut control,
            check(),
            |_, control| {
                control.at_header();
                Ok(())
            },
            |_, _| {
                visited = true;
                Ok(())
            },
        );
        assert!(control.header_seen);
        let ledger = Arc::clone(&control.inner.ledger);
        if limit < q {
            let error = result.unwrap_err();
            assert!(matches!(
                error.cause(),
                CompleteCause::Resource(Reason::Reserve(5))
            ));
            assert!(
                !visited,
                "one less refuses before ReaderBuilder/Arrow visitation"
            );
            assert_eq!(control.inner.requests.len(), 4);
            let held = ledger.used.load(Ordering::Acquire);
            assert_eq!(
                held,
                control.inner.requests.iter().sum::<u64>() - control.inner.requests[3]
            );
            drop(control);
            assert_eq!(ledger.used.load(Ordering::Acquire), held);
            drop(error);
        } else {
            let complete = result.unwrap();
            assert!(visited);
            assert_eq!(complete.observation().rows, 2);
            drop(control);
            assert!(ledger.used.load(Ordering::Acquire) > 0);
            drop(complete);
        }
        assert_eq!(ledger.used.load(Ordering::Acquire), 0);
    }
}
