//! UNCOMPILED/UNRUN. Fixed source fixtures and actual SDK-W component tests;
//! none substitutes for native held-source/Some/Required/account qualification.
use super::*;
use arrow_array::{BooleanArray, Float64Array, Int32Array, Int64Array, StringArray};
use bytes::Bytes;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use prisena_parquet_admission::physical::PhysicalControl;
use std::{cell::Cell, sync::atomic::AtomicUsize};

const DELETE: &[u8] =
    include_bytes!("../../../../../../crates/prisena-hudi/checks/log_framing/fixtures/03.hudi-log");
const LOG09: &[u8] =
    include_bytes!("../../../../../../crates/prisena-hudi/checks/log_framing/fixtures/09.hudi-log");
const SF: &[u8] =
    include_bytes!("../../checks/mor_identity/testdata/trips-base-san-francisco.parquet");
const SAO: &[u8] =
    include_bytes!("../../checks/mor_identity/testdata/trips-base-sao-paulo.parquet");
const CHENNAI: &[u8] =
    include_bytes!("../../checks/mor_identity/testdata/trips-base-chennai.parquet");
fn raw_frames(bytes: &[u8]) -> Vec<Frame<'_>> {
    let mut frames = Vec::new();
    log_framing::visit(
        bytes,
        &Default::default(),
        || Ok::<_, ()>(()),
        |f| {
            frames.push(f);
            Ok(())
        },
    )
    .unwrap();
    frames
}
fn captured(bytes: &[u8]) -> log_framing::ranges::OwnedMetadata {
    let frames = raw_frames(bytes);
    let usage = log_framing::ranges::Usage::default();
    log_framing::ranges::capture(
        bytes.len(),
        &Default::default(),
        &usage,
        |at, dst| {
            assert!(
                frames
                    .iter()
                    .all(|f| at + dst.len() <= f.content().range().start
                        || at >= f.content().range().end)
            );
            dst.copy_from_slice(&bytes[at..at + dst.len()]);
            Ok::<_, ()>(())
        },
        || Ok(()),
    )
    .unwrap()
}
// Published reader is an INDEPENDENT trusted-fixture oracle only. Production
// exclusively uses checked helper + actual HeldRange; no stock path is added.
fn trusted(bytes: &'static [u8]) -> Vec<RecordBatch> {
    ParquetRecordBatchReaderBuilder::try_new(Bytes::from_static(bytes))
        .unwrap()
        .with_batch_size(2)
        .build()
        .unwrap()
        .map(|b| b.unwrap())
        .collect()
}
fn utf8<'a>(batch: &'a RecordBatch, name: &str, row: usize) -> &'a str {
    batch
        .column(batch.schema_ref().index_of(name).unwrap())
        .as_any()
        .downcast_ref::<StringArray>()
        .unwrap()
        .value(row)
}
fn key(batch: &RecordBatch, row: usize) -> &str {
    utf8(batch, "_hoodie_record_key", row)
}

#[test]
fn exact_working_layouts_are_distinct_from_cow_and_sdk_driver_is_not_reserved_twice() {
    let native = native_quote().unwrap();
    assert!(native >= Layout::new::<MorBatches>().size() + Layout::new::<MorPaidError>().size());
    assert_eq!(
        working_control_quote().unwrap(),
        native
            + prisena_plugin_sdk::blocking_source::funded_source_execution_control_bytes().unwrap()
    );
    let budget = working_budget().unwrap();
    assert_eq!(
        budget.bytes,
        working_control_quote().unwrap()
            + MAX_LOG_BYTES
            + PhysicalLimits::hudi_v6_cow().max_working_bytes as usize
            + ALIAS_BYTES
            + SINGLE_ROW_BYTES
            + QueryTableReads::read_storage_bytes(IO_QUANTUM).unwrap()
            + QueryTableReads::read_storage_bytes(0).unwrap()
    );
    assert_eq!(
        budget.metadata_reads,
        (MAX_PHYSICAL as u64) * (PhysicalLimits::hudi_v6_cow().footer.max_input_bytes as u64 + 12)
    );
    assert_eq!(
        budget.data_reads,
        MAX_PHYSICAL as u64 * RangeLimits::bounded_columns().max_requested_bytes
            + MAX_LOG_BYTES as u64
    );
    assert_eq!(
        budget.total_reads,
        budget.metadata_reads + budget.data_reads
    );
    assert_eq!(GRAPH_WORK, value_alias::Limits::default().work);
}
#[test]
fn source_work_admission_is_one_call_wide_and_cannot_renew_per_file() {
    let mut work = Work::new();
    for _ in 0..MAX_PHYSICAL {
        work.physical().unwrap();
    }
    assert!(work.physical().is_err());
    Work::debit(&mut work.alias_bytes, ALIAS_BYTES).unwrap();
    assert!(Work::debit(&mut work.alias_bytes, 1).is_err());
    Work::debit(&mut work.graph, GRAPH_WORK).unwrap();
    assert!(Work::debit(&mut work.graph, 1).is_err());
}
#[test]
fn real_whole_frames_bind_exact_original_prefix_trailer_and_every_header_range() {
    for raw in [DELETE, LOG09] {
        let metadata = captured(raw);
        let work = RefCell::new(Work::new());
        for frame in raw_frames(raw) {
            bind_frame(raw, frame, metadata.frame(frame.ordinal()).unwrap(), &work).unwrap();
        }
    }
    let metadata = captured(LOG09);
    let mut changed = LOG09.to_vec();
    changed[34] = b'1';
    let frame = raw_frames(&changed)[0];
    assert!(
        bind_frame(
            &changed,
            frame,
            metadata.frame(0).unwrap(),
            &RefCell::new(Work::new())
        )
        .is_err()
    );
    let mut changed = LOG09.to_vec();
    changed[2973] = b'?';
    let frame = raw_frames(&changed)[0];
    assert!(matches!(
        bind_frame(
            &changed,
            frame,
            metadata.frame(0).unwrap(),
            &RefCell::new(Work::new())
        ),
        Err(Stop::Refused("MOR embedded PAR1 envelope"))
    ));
}
#[test]
fn late_reverse_length_and_nonparquet_body_never_create_a_partial_full_frame_set() {
    let mut raw = LOG09.to_vec();
    raw.extend(LOG09);
    let n = raw.len();
    raw[n - 1] ^= 1;
    let visited = Cell::new(0usize);
    assert!(
        log_framing::visit(
            &raw,
            &Default::default(),
            || Ok::<_, ()>(()),
            |_| {
                visited.set(visited.get() + 1);
                Ok(())
            }
        )
        .is_err()
    );
    assert_eq!(visited.get(), 0);
    for bad in [
        b"".as_slice(),
        b"PAR1",
        b"PAR1x\0\0\0\0PAR1",
        b"PAR1x\xff\xff\xff\xffPAR1",
    ] {
        assert!(!envelope(bad));
    }
}
#[test]
fn actual_delete_v3_typed_events_select_real_full_rows_e_f_g_i_j_not_eight_physical_rows() {
    let groups = [trusted(SF), trusted(SAO), trusted(CHENNAI)];
    let partitions = ["city=san_francisco", "city=sao_paulo", "city=chennai"];
    let mut owned = Vec::new();
    let mut inputs = Vec::new();
    for (group, batches) in groups.iter().enumerate() {
        for batch in batches {
            owned.push((group, batch));
        }
    }
    for (group, batch) in &owned {
        inputs.push(BatchDeclaration {
            batch,
            partition: partitions[*group],
            file_group: *group as u32,
        });
    }
    let mut base = Vec::new();
    let mut base_at = Vec::new();
    mor_identity::visit_identities_for(
        mor_identity::ProfileDeclaration::V6TripsStoredKeyLegacyOverwrite,
        &inputs,
        &[],
        Default::default(),
        || Ok::<_, ()>(()),
        |at, value| {
            base.push(value);
            base_at.push(Address {
                batch: at.batch,
                row: at.row,
            });
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(base.len(), 8);
    let frame = raw_frames(DELETE)[0];
    let mut changes = Vec::new();
    delete_v3::visit(
        frame,
        Default::default(),
        || Ok::<_, ()>(()),
        |d| {
            assert_eq!(d.ordering(), delete_v3::Ordering::DefaultIntZero);
            let key = d.key().value().unwrap().value();
            let partition = d.partition().value().unwrap().value();
            assert_eq!(partition, partitions[0]);
            changes.push(LogChange::DedicatedDelete(DeleteIdentity {
                key,
                partition,
                file_group: 0,
                ordering: d.ordering(),
            }));
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(changes.len(), 3);
    let selected = select_addresses(
        &base,
        &changes,
        &base_at,
        &vec![None; changes.len()],
        || Ok(()),
    )
    .unwrap();
    assert_eq!(selected.len(), 5);
    let mut rows = selected
        .iter()
        .map(|at| {
            let batch = inputs[at.batch].batch;
            let ts = batch
                .column(batch.schema_ref().index_of("ts").unwrap())
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .value(at.row);
            assert_eq!(key(batch, at.row), utf8(batch, "uuid", at.row));
            let fare = batch
                .column(batch.schema_ref().index_of("fare").unwrap())
                .as_any()
                .downcast_ref::<Float64Array>()
                .unwrap()
                .value(at.row);
            (
                utf8(batch, "rider", at.row).to_owned(),
                ts,
                utf8(batch, "uuid", at.row).to_owned(),
                utf8(batch, "driver", at.row).to_owned(),
                fare.to_bits(),
                utf8(batch, "city", at.row).to_owned(),
            )
        })
        .collect::<Vec<_>>();
    rows.sort();
    // Independent original SQL, not selected output used to manufacture an oracle.
    assert_eq!(
        rows,
        vec![
            (
                "rider-E".into(),
                1695332066204,
                "1dced545-862b-4ceb-8b43-d2a568f6616b".into(),
                "driver-O".into(),
                93.50f64.to_bits(),
                "san_francisco".into()
            ),
            (
                "rider-F".into(),
                1695516137016,
                "e3cf430c-889d-4015-bc98-59bdce1e530c".into(),
                "driver-P".into(),
                34.15f64.to_bits(),
                "sao_paulo".into()
            ),
            (
                "rider-G".into(),
                1695376420876,
                "7a84095f-737f-40bc-b62f-6b69664712d2".into(),
                "driver-Q".into(),
                43.40f64.to_bits(),
                "sao_paulo".into()
            ),
            (
                "rider-I".into(),
                1695173887231,
                "3eeb61f7-c2b0-4636-99bd-5d7a5a1d2c04".into(),
                "driver-S".into(),
                41.06f64.to_bits(),
                "chennai".into()
            ),
            (
                "rider-J".into(),
                1695115999911,
                "c8abbe79-8d89-47ea-b4ce-4d224bae5bfa".into(),
                "driver-T".into(),
                17.85f64.to_bits(),
                "chennai".into()
            ),
        ]
    );
    assert!(selected.iter().all(|at| !matches!(
        utf8(inputs[at.batch].batch, "rider", at.row),
        "rider-A" | "rider-C" | "rider-D"
    )));
    let physical_sf = base.iter().filter(|r| r.partition == partitions[0]).count();
    let snapshot_sf = selected.iter().filter(|at| owned[at.batch].0 == 0).count();
    assert_eq!(
        (physical_sf, snapshot_sf),
        (4, 1),
        "filter must run after delete selection"
    );
    assert_eq!(
        select_addresses(&base, &[], &base_at, &[], || Ok(()))
            .unwrap()
            .len(),
        8,
        "real base-only is the distinct read-optimized counterexample"
    );
    let mut late = changes.clone();
    late.push(changes[0]);
    assert!(select_addresses(&base, &late, &base_at, &vec![None; late.len()], || Ok(())).is_err());
}
#[test]
fn original_update_fixture_replaces_alice_before_filter_and_keeps_original_addresses() {
    let raw = [
        include_bytes!("../../checks/mor_identity/testdata/base-10.parquet").as_slice(),
        include_bytes!("../../checks/mor_identity/testdata/base-20.parquet").as_slice(),
        include_bytes!("../../checks/mor_identity/testdata/base-30.parquet").as_slice(),
    ];
    let groups = raw.map(trusted);
    let log = trusted(include_bytes!(
        "../../checks/mor_identity/testdata/log-10-content.parquet"
    ));
    let mut all = Vec::new();
    let partitions = ["10", "20", "30"];
    for (g, bs) in groups.iter().enumerate() {
        for b in bs {
            all.push((g, b));
        }
    }
    let base_inputs = all
        .iter()
        .map(|(g, b)| BatchDeclaration {
            batch: b,
            partition: partitions[*g],
            file_group: *g as u32,
        })
        .collect::<Vec<_>>();
    let log_inputs = log
        .iter()
        .map(|b| BatchDeclaration {
            batch: b,
            partition: "10",
            file_group: 0,
        })
        .collect::<Vec<_>>();
    let mut base = Vec::new();
    let mut changes = Vec::new();
    let mut base_at = Vec::new();
    let mut log_at = Vec::new();
    mor_identity::visit_identities_for(
        mor_identity::ProfileDeclaration::V6SimpleStoredKeyLegacyOverwrite,
        &base_inputs,
        &log_inputs,
        Default::default(),
        || Ok::<_, ()>(()),
        |at, row| {
            match at.side {
                Side::Base => {
                    base.push(row);
                    base_at.push(Address {
                        batch: at.batch,
                        row: at.row,
                    });
                }
                Side::Log => {
                    changes.push(LogChange::Data(row));
                    log_at.push(Some(Address {
                        batch: base_inputs.len() + at.batch,
                        row: at.row,
                    }));
                }
            }
            Ok(())
        },
    )
    .unwrap();
    let selected = select_addresses(&base, &changes, &base_at, &log_at, || Ok(())).unwrap();
    assert_eq!(selected.len(), 4);
    let batch = |a: Address| {
        if a.batch < base_inputs.len() {
            base_inputs[a.batch].batch
        } else {
            log_inputs[a.batch - base_inputs.len()].batch
        }
    };
    let mut rows = selected
        .iter()
        .map(|&a| {
            let b = batch(a);
            let id = b
                .column(b.schema_ref().index_of("id").unwrap())
                .as_any()
                .downcast_ref::<Int32Array>()
                .unwrap()
                .value(a.row);
            let active = b
                .column(b.schema_ref().index_of("isActive").unwrap())
                .as_any()
                .downcast_ref::<BooleanArray>()
                .unwrap()
                .value(a.row);
            (id, utf8(b, "name", a.row).to_owned(), active)
        })
        .collect::<Vec<_>>();
    rows.sort();
    assert_eq!(
        rows,
        [
            (1, "Alice".into(), false),
            (2, "Bob".into(), false),
            (3, "Carol".into(), true),
            (4, "Diana".into(), true)
        ]
    );
    assert!(
        !rows.iter().find(|r| r.0 == 1).unwrap().2,
        "pre-filtered BASE Alice=true would be wrong"
    );
}
#[test]
fn late_duplicate_crossgroup_and_foreign_delete_address_refuse_before_returning_any_selection() {
    let row = RowIdentity {
        key: "k",
        partition: "p",
        file_group: 0,
        ordering: 100,
        deleted: false,
    };
    let at = [Address { batch: 0, row: 0 }];
    let delete = DeleteIdentity {
        key: "k",
        partition: "p",
        file_group: 0,
        ordering: delete_v3::Ordering::Long(0),
    };
    assert!(
        select_addresses(
            &[row],
            &[LogChange::DedicatedDelete(delete)],
            &at,
            &[None],
            || Ok(())
        )
        .unwrap()
        .is_empty()
    );
    let conflict = DeleteIdentity {
        file_group: 1,
        ..delete
    };
    assert!(matches!(
        select_addresses(
            &[row],
            &[LogChange::DedicatedDelete(conflict)],
            &at,
            &[None],
            || Ok(())
        ),
        Err(Cause::Selection(_))
    ));
    let changes = [LogChange::Data(row), LogChange::DedicatedDelete(delete)];
    assert!(matches!(
        select_addresses(&[row], &changes, &at, &[Some(at[0]), None], || Ok(())),
        Err(Cause::Selection(_))
    ));
    assert!(select_addresses(&[row], &[LogChange::Data(row)], &at, &[None], || Ok(())).is_err());
}
#[test]
fn every_selection_checkpoint_preserves_original_shared_error_and_allocation_failure_is_fallible() {
    let row = RowIdentity {
        key: "k",
        partition: "p",
        file_group: 0,
        ordering: 7,
        deleted: false,
    };
    let at = [Address { batch: 0, row: 0 }];
    let calls = Cell::new(0usize);
    select_addresses(&[row], &[], &at, &[], || {
        calls.set(calls.get() + 1);
        Ok(())
    })
    .unwrap();
    for stop_at in 1..=calls.get() {
        let original = Arc::new(DataFusionError::Execution("fixture checkpoint".into()));
        let reached = Cell::new(0usize);
        let result = select_addresses(&[row], &[], &at, &[], || {
            reached.set(reached.get() + 1);
            if reached.get() == stop_at {
                Err(Stop::Read(ReadError::Checkpoint(DataFusionError::Shared(
                    original.clone(),
                ))))
            } else {
                Ok(())
            }
        });
        let Err(Cause::Read(ReadError::Checkpoint(DataFusionError::Shared(observed)))) = result
        else {
            panic!("original checkpoint cause")
        };
        assert!(Arc::ptr_eq(&original, &observed));
        assert_eq!(reached.get(), stop_at);
    }
    // Component-only native Vec failure observation; no synthetic Some grant.
    let (result, _, _) = crate::test_alloc::measure_with_failure(1, || {
        select_addresses(&[row], &[], &at, &[], || Ok(()))
    });
    assert!(matches!(result, Err(Cause::Allocation)));
}

#[test]
fn start_closed_race_returns_actual_checkpoint_shared_cause() {
    let original = Arc::new(DataFusionError::Execution("fixture stopped".into()));
    let source = original.clone();
    let checkpoint: ScanCheckpoint = Arc::new(move || Err(DataFusionError::Shared(source.clone())));
    let DataFusionError::Shared(observed) = starting_read(ReadError::Closed, &checkpoint) else {
        panic!("cooperative source close")
    };
    assert!(Arc::ptr_eq(&original, &observed));
}

// Real SDK-minted original W, not a local ledger or fabricated permission. This
// still uses a trusted in-memory fixture source, so it is NOT native Some/held-
// source/Required qualification for mor_scan::start.
struct TestWorking {
    owner: QueryWorkingOwner,
    checkpoint: ScanCheckpoint,
}
impl PhysicalControl for TestWorking {
    type Error = ReadError;
    type Permit = Permit;
    fn checkpoint(&mut self) -> std::result::Result<(), ReadError> {
        (self.checkpoint)().map_err(ReadError::Checkpoint)
    }
    fn reserve(&mut self, n: u64) -> std::result::Result<Permit, ReadError> {
        self.checkpoint()?;
        Ok(Permit::Working {
            _original: self
                .owner
                .reserve(usize::try_from(n).map_err(|_| ReadError::Scratch)?)?,
        })
    }
}
struct TestPlanning<'a>(&'a prisena_plugin_sdk::query_funding::QueryPlanningOwner);
impl PhysicalControl for TestPlanning<'_> {
    type Error = ReadError;
    type Permit = Permit;
    fn checkpoint(&mut self) -> std::result::Result<(), ReadError> {
        Ok(())
    }
    fn reserve(&mut self, n: u64) -> std::result::Result<Permit, ReadError> {
        Ok(Permit::Planning {
            _original: self
                .0
                .reserve(usize::try_from(n).map_err(|_| ReadError::Scratch)?)?,
        })
    }
}
fn source_arc_bytes(n: usize) -> usize {
    Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::array::<u8>(n).unwrap())
        .unwrap()
        .0
        .pad_to_align()
        .size()
}
struct OneRow {
    row: Option<RecordBatch>,
    _original: WorkingLease,
}
impl Iterator for OneRow {
    type Item = Result<RecordBatch>;
    fn next(&mut self) -> Option<Self::Item> {
        self.row.take().map(Ok)
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn sdk_original_w_and_physical_lease_survive_producer_drop_until_last_empty_raw_alias() {
    use prisena_parquet_admission::physical::prepare_owned_with_options;
    use prisena_plugin_sdk::{
        blocking_source::funded_blocking_batch_source, query_funding::QueryPlanningOwner,
    };
    let task = Arc::new(TaskContext::default());
    let pool = task.memory_pool().clone();
    let task_weak = Arc::downgrade(&task);
    // Explicit finite component-test allowances, not production policy/profile.
    let planning = QueryPlanningOwner::admit(&task, 96 * 1024 * 1024).unwrap();
    let source_cover = planning.reserve(source_arc_bytes(SF.len())).unwrap();
    let mut p = TestPlanning(&planning);
    let prepared = prepare_owned_with_options(
        Arc::<[u8]>::from(SF),
        source_cover,
        PhysicalLimits::hudi_v6_cow(),
        PhysicalOptions::hudi_v6_cow(),
        &mut p,
    )
    .unwrap();
    let values = prepared.owned_arrow_schema(&mut p).unwrap();
    drop(prepared);
    let original_schema = values.schema().clone();
    let declaration_values = values.clone();
    let source = funded_blocking_batch_source(
        original_schema.clone(),
        160 * 1024 * 1024,
        planning.clone(),
        move |_, checkpoint, working| {
            let native_bytes = Layout::new::<OneRow>().size()
                + Layout::array::<usize>(PhysicalLimits::hudi_v6_cow().max_leaves)
                    .unwrap()
                    .size();
            let native = working.reserve(native_bytes).unwrap();
            let source_cover = working.reserve(source_arc_bytes(SF.len())).unwrap();
            let mut control = TestWorking {
                owner: working.clone(),
                checkpoint: checkpoint.clone(),
            };
            let prepared = prepare_owned_with_options(
                Arc::<[u8]>::from(SF),
                source_cover,
                PhysicalLimits::hudi_v6_cow(),
                PhysicalOptions::hudi_v6_cow(),
                &mut control,
            )
            .unwrap();
            let mut leaves = Vec::new();
            leaves
                .try_reserve_exact(PhysicalLimits::hudi_v6_cow().max_leaves)
                .unwrap();
            assert_eq!(leaves.capacity(), PhysicalLimits::hudi_v6_cow().max_leaves);
            leaves.extend(0..prepared.schema().num_columns());
            let mut reader = prepared.reader(&leaves, 256, control).unwrap();
            let (batch, _, lease) = reader.next().unwrap().unwrap().into_parts();
            assert!(reader.next().is_none());
            assert!(reader.is_complete());
            let mut control = TestWorking {
                owner: working,
                checkpoint,
            };
            assert_eq!(
                batch.schema_ref().as_ref(),
                declaration_values.schema().as_ref()
            );
            let batch = batch
                .with_schema(declaration_values.schema().clone())
                .unwrap();
            let batch = value_alias::attach(
                value_alias::Input::new(batch, lease),
                Default::default(),
                &mut control,
            )
            .unwrap();
            let row = original_row::slice(&batch, 0, Default::default(), &mut control).unwrap();
            assert!(Arc::ptr_eq(row.schema_ref(), declaration_values.schema()));
            drop(batch);
            drop(reader);
            drop(prepared);
            Ok(Box::new(OneRow {
                row: Some(row),
                _original: native,
            }) as BlockingBatches)
        },
    )
    .unwrap();
    let rows = datafusion::physical_plan::common::collect(source.execute(task.clone()))
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].num_rows(), 1);
    assert!(Arc::ptr_eq(rows[0].schema_ref(), &original_schema));
    let ts = rows[0]
        .column(rows[0].schema_ref().index_of("ts").unwrap())
        .to_data();
    let raw = ts.buffers()[0].clone();
    let empty = raw.slice_with_length(0, 0);
    assert_eq!(empty.len(), 0);
    drop(raw);
    drop(ts);
    drop(rows);
    source.drain.close_and_wait().await.unwrap();
    drop(source);
    drop(original_schema);
    drop(values);
    drop(planning);
    drop(task);
    assert!(
        task_weak.upgrade().is_none(),
        "no value alias stores actualTask"
    );
    assert!(
        pool.reserved() > 0,
        "original W remains after source/reader/runtime task payloads drain"
    );
    drop(empty);
    assert_eq!(
        pool.reserved(),
        0,
        "only actual last buffer Drop releases original P/W"
    );
}

#[test]
fn leaf_policy_and_unsupported_refusals_never_claim_malformed_input() {
    fn check(cause: Cause, expected: NativeFailure) {
        assert_eq!(cause.classification().labels(), expected.labels());
    }
    for axis in [
        log_framing::Axis::Blocks,
        log_framing::Axis::HeaderEntries,
        log_framing::Axis::TotalHeaderEntries,
        log_framing::Axis::HeaderBytes,
        log_framing::Axis::TotalHeaderBytes,
        log_framing::Axis::Depth,
    ] {
        check(
            Cause::Framing(log_framing::Error::Limit { axis, offset: 17 }),
            NativeFailure::BudgetStorage,
        );
    }
    for axis in [
        log_framing::Axis::ValueBytes,
        log_framing::Axis::ContentBytes,
    ] {
        check(
            Cause::Framing(log_framing::Error::Limit { axis, offset: 17 }),
            NativeFailure::BudgetValues,
        );
    }
    check(
        Cause::Framing(log_framing::Error::Limit {
            axis: log_framing::Axis::Work,
            offset: 17,
        }),
        NativeFailure::BudgetWork,
    );
    check(
        Cause::Framing(log_framing::Error::Quote(
            log_framing::QuoteError::InputBytes,
        )),
        NativeFailure::BudgetStorage,
    );
    for field in [
        log_framing::Unsupported::Format,
        log_framing::Unsupported::BlockType,
        log_framing::Unsupported::HeaderKey,
        log_framing::Unsupported::FooterEntries,
    ] {
        check(
            Cause::Framing(log_framing::Error::Unsupported {
                field,
                value: 99,
                offset: 17,
            }),
            NativeFailure::UnsupportedPhysical,
        );
    }
    for axis in [
        delete_v3::Axis::ContentBytes,
        delete_v3::Axis::DatumBytes,
        delete_v3::Axis::Records,
        delete_v3::Axis::ArrayBlocks,
        delete_v3::Axis::KeyBytes,
        delete_v3::Axis::PartitionBytes,
        delete_v3::Axis::TextBytes,
        delete_v3::Axis::Depth,
    ] {
        check(
            Cause::Delete(delete_v3::Error::Limit { axis, offset: 17 }),
            NativeFailure::BudgetValues,
        );
    }
    check(
        Cause::Delete(delete_v3::Error::Limit {
            axis: delete_v3::Axis::Work,
            offset: 17,
        }),
        NativeFailure::BudgetWork,
    );
    for field in [
        delete_v3::Unsupported::BlockType,
        delete_v3::Unsupported::ContentVersion,
        delete_v3::Unsupported::OrderingWrapper,
        delete_v3::Unsupported::NonDefaultInt,
    ] {
        check(
            Cause::Delete(delete_v3::Error::Unsupported {
                field,
                value: 99,
                offset: 17,
            }),
            NativeFailure::UnsupportedPhysical,
        );
    }
    for (axis, expected) in [
        ("identity work", NativeFailure::BudgetWork),
        ("rows", NativeFailure::BudgetValues),
    ] {
        check(Cause::Identity(mor_identity::Error::Limit(axis)), expected);
        check(
            Cause::Selection(merge_selection::TypedError::Selection(
                merge_selection::Error::Limit(axis),
            )),
            expected,
        );
    }
    for error in [
        mor_identity::Error::Profile("payload"),
        mor_identity::Error::UnknownProperty,
    ] {
        check(Cause::Identity(error), NativeFailure::UnsupportedPhysical);
    }
    check(
        Cause::Selection(merge_selection::TypedError::NullDeleteOrdering { log: 0 }),
        NativeFailure::UnsupportedPhysical,
    );
    check(
        Cause::Selection(merge_selection::TypedError::Selection(
            merge_selection::Error::DeletionUnsupported(merge_selection::Selected {
                side: Side::Log,
                ordinal: 0,
            }),
        )),
        NativeFailure::UnsupportedPhysical,
    );
    // Genuine malformed bytes/identity remain separate from finite policy and
    // compatibility refusals. This regression checks the eventual Guard label.
    check(
        Cause::Framing(log_framing::Error::Invalid {
            failure: log_framing::Failure::ReverseLength,
            offset: 17,
        }),
        NativeFailure::MalformedPhysical,
    );
    check(
        Cause::Delete(delete_v3::Error::Invalid {
            failure: delete_v3::Failure::VarintOverflow,
            offset: 17,
        }),
        NativeFailure::MalformedPhysical,
    );
    check(
        Cause::Identity(mor_identity::Error::Schema("stored fields")),
        NativeFailure::Schema,
    );
    check(
        Cause::Selection(merge_selection::TypedError::Selection(
            merge_selection::Error::DuplicateKey {
                side: Side::Log,
                first: 0,
                second: 1,
            },
        )),
        NativeFailure::MalformedPhysical,
    );
}

#[test]
fn original_row_work_and_storage_refusals_keep_their_guard_failure_class() {
    for (kind, axis, expected) in [
        (original_row::Kind::Limit, "work", NativeFailure::BudgetWork),
        (
            original_row::Kind::Limit,
            "requested storage",
            NativeFailure::BudgetAlias,
        ),
        (
            original_row::Kind::Unsupported,
            "type",
            NativeFailure::UnsupportedAlias,
        ),
        (
            original_row::Kind::Allocation,
            "allocation",
            NativeFailure::Allocation,
        ),
        (
            original_row::Kind::Malformed,
            "row index",
            NativeFailure::MalformedAlias,
        ),
    ] {
        assert_eq!(original_row_failure(kind, axis).labels(), expected.labels());
    }
}
