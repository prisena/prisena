//! Missing finite matrix cells from the independent bridge Spec review.
//! These tests never turn sliced projections into Complete provenance.
use super::*;
use arrow_array::{Array, Int64Array, ListArray, StructArray};
use std::cell::{Cell, RefCell};

// Owns the ACTUAL parsed writer, without a strong ledger reference or another
// heap allocation. The observation is recorded only AFTER its real Schema Drop.
struct ObservedWriter {
    value: Option<Schema>,
    ledger: Weak<Ledger>,
}
impl Drop for ObservedWriter {
    fn drop(&mut self) {
        drop(self.value.take());
        // A failing ledger Drop must not cause a second panic while unwinding.
        if let Some(ledger) = self.ledger.upgrade() {
            ledger.writer_dropped.store(true, Ordering::SeqCst);
        }
    }
}

#[test]
fn sliced_admitted_root_list_and_struct_keep_offsets_values_bits_and_exact_prior_copy_payment() {
    for null_first in [true, false] {
        let rich = fixtures::rich_fixture(null_first, Codec::Null);
        // A real first record supplies child values before every tested List
        // offset. The retained three records include all original null/bits.
        let mut rows = vec![rich.values[0].clone()];
        rows.extend(rich.values.clone());
        let fixture = fixtures::body(rich.writer, rows, &[], Codec::Null);
        let oracle = Reader::new(fixture.bytes.as_slice())
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(oracle.len(), 4);
        for one_less in [false, true] {
            let (mut current, pool) = Current::new();
            current.track_allocations = true;
            let (bytes, owner) = source(&current, &fixture.bytes);
            let alive = current.alive();
            let header_alive = alive.clone();
            let state = RefCell::new(State::default());
            let copied = Cell::new(false);
            let measured = Cell::new(None);
            let allocated = Cell::new(None);
            let complete = check_complete(
                bytes,
                owner,
                CompleteCodec::Null,
                &mut current,
                alive,
                |inspection, control| {
                    header(
                        &mut state.borrow_mut(),
                        inspection,
                        Kind::Values,
                        control,
                        &header_alive,
                    )
                },
                |batch, control| {
                    assert_eq!(batch.num_rows(), 4);
                    // This declared finite fixture view allowance is prepaid
                    // on the same original ledger BEFORE Arrow slice wrappers.
                    // It is not a production Arrow-view allocation estimate.
                    let view_payment = control
                        .reserve_working(OFFICIAL as u64)
                        .map_err(CompleteCause::Resource)?;
                    control.checkpoint().map_err(CompleteCause::Interrupted)?;
                    whole_import_start();
                    let selected = batch.slice(1, 3);
                    whole_import_within_prepaid_fixture_scope();
                    assert_eq!(selected.num_rows(), 3);
                    let lists = selected
                        .column_by_name("list")
                        .unwrap()
                        .as_any()
                        .downcast_ref::<ListArray>()
                        .unwrap();
                    let original_lists = batch
                        .column_by_name("list")
                        .unwrap()
                        .as_any()
                        .downcast_ref::<ListArray>()
                        .unwrap();
                    assert!(lists.value_offsets()[0] > 0);
                    assert!(Arc::ptr_eq(lists.values(), original_lists.values()));
                    let nullable_lists = selected
                        .column_by_name("nullable_list")
                        .unwrap()
                        .as_any()
                        .downcast_ref::<ListArray>()
                        .unwrap();
                    assert!(nullable_lists.value_offsets()[0] > 0);
                    assert_eq!(nullable_lists.nulls().unwrap().offset(), 1);
                    let structs = selected
                        .column_by_name("nullable_record")
                        .unwrap()
                        .as_any()
                        .downcast_ref::<StructArray>()
                        .unwrap();
                    let original_structs = batch
                        .column_by_name("nullable_record")
                        .unwrap()
                        .as_any()
                        .downcast_ref::<StructArray>()
                        .unwrap();
                    // StructArray reports offset zero by design; its child
                    // buffers and validity really carry the sliced offset.
                    assert_eq!(structs.nulls().unwrap().offset(), 1);
                    let child = structs
                        .column(0)
                        .as_any()
                        .downcast_ref::<Int64Array>()
                        .unwrap();
                    let original_child = original_structs
                        .column(0)
                        .as_any()
                        .downcast_ref::<Int64Array>()
                        .unwrap();
                    assert_eq!(
                        child.values().as_ptr(),
                        original_child.values()[1..].as_ptr()
                    );
                    assert_eq!(child.nulls().unwrap().offset(), 1);
                    let mut state = state.borrow_mut();
                    let cost = values::measure(state.writer.as_ref().unwrap(), &selected).unwrap();
                    assert_eq!(cost.rows, 3);
                    assert!(
                        cost.heap > 0
                            && cost.records > 3
                            && cost.union_boxes > 0
                            && cost.arrays > 0
                    );
                    measured.set(Some(cost));
                    if one_less {
                        control.limit = Some((control.requests.len(), cost.heap - 1));
                    }
                    let paid = control
                        .reserve_working(cost.heap as u64)
                        .map_err(CompleteCause::Resource)?;
                    state.permits.push(paid).unwrap();
                    control.checkpoint().map_err(CompleteCause::Interrupted)?;
                    control.constructor(Constructor::ValueBatch(cost));
                    control.checkpoint().map_err(CompleteCause::Interrupted)?;
                    copied.set(true);
                    let State { writer, values, .. } = &mut *state;
                    let result = values::append(writer.as_ref().unwrap(), &selected, values);
                    let requests = allocation_stop().unwrap();
                    allocated.set(Some(requests));
                    assert_eq!(requests.requested, cost.heap);
                    assert_eq!(requests.reallocations, 0);
                    assert!(requests.allocations > 0);
                    drop(selected); // no raw view escapes its prior payment
                    drop(view_payment);
                    result.map_err(|e| shape(&mut state, e))
                },
            );
            let mut state = state.into_inner();
            assert_eq!(measured.get().unwrap().rows, 3);
            let weak = Arc::downgrade(&current.ledger);
            if one_less {
                assert!(!copied.get());
                assert!(allocated.get().is_none() && state.values.is_empty());
                let failure = complete.unwrap_err();
                let CompleteCause::Resource(original) = failure.cause() else {
                    panic!("prior Value copy split must refuse")
                };
                assert!(Arc::ptr_eq(&original.identity, &current.identity));
                assert!(current.value_requests.is_empty());
                drop(current);
                assert_eq!(pool.reserved(), ORIGINAL);
                drop(state);
                assert_eq!(
                    pool.reserved(),
                    ORIGINAL,
                    "original Complete failure is still owned"
                );
                drop(failure);
            } else {
                assert!(copied.get() && allocated.get().is_some());
                let complete = complete.unwrap();
                assert_eq!(complete.observation().rows, 4);
                assert_eq!(
                    complete.observation().physical_eof,
                    fixture.bytes.len() as u64
                );
                assert_eq!(state.values.len(), 3);
                for (actual, expected) in state.values.iter().zip(&oracle[1..]) {
                    same_value(actual, expected);
                }
                let observed_writer = ObservedWriter {
                    value: state.writer.take(),
                    ledger: weak.clone(),
                };
                assert!(observed_writer.value.is_some());
                current.ledger.writer_dropped.store(false, Ordering::SeqCst);
                let output = Owned {
                    value: state.values,
                    observation: complete.observation(),
                    _permits: state.permits,
                };
                // Every borrowed view died in the visitor. This projection is
                // never promoted to the bridge's sealed CheckedValues token.
                drop(complete);
                drop(current);
                assert_eq!(pool.reserved(), ORIGINAL);
                // The partially moved State still owns these temporaries.
                // Destroy every actual object while output's original official
                // allowance is alive; the weak Drop observer proves this order.
                drop(state.first.take());
                drop(observed_writer);
                drop(state.metadata.take());
                drop(output);
            }
            assert!(weak.upgrade().is_none());
            assert_eq!(pool.reserved(), 0);
        }
    }
}

#[test]
fn original_negative_count_sized_collection_blocks_match_positive_apache_values_and_malformed_sizes_refuse()
 {
    let (canonical, sized) = fixtures::sized_array_fixture(0);
    assert_ne!(canonical.bytes, sized.bytes);
    let oracle = Reader::new(canonical.bytes.as_slice())
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(oracle.len(), 2);
    let alternate = Reader::new(sized.bytes.as_slice())
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(alternate.len(), 2);
    for (actual, expected) in alternate.iter().zip(&oracle) {
        same_value(actual, expected);
    }
    for fixture in [&canonical, &sized] {
        let (mut current, pool) = Current::new();
        current.track_allocations = true;
        let output = decode(fixture, &mut current).unwrap();
        assert_eq!(output.get().len(), 2);
        assert_eq!(output.observation().rows, 2);
        assert_eq!(
            output.observation().physical_eof,
            fixture.bytes.len() as u64
        );
        for (actual, expected) in output.get().iter().zip(&oracle) {
            same_value(actual, expected);
        }
        for ((_, cost), actual) in current
            .value_requests
            .iter()
            .zip(&current.copied_allocations)
        {
            assert_eq!(actual.requested, cost.heap);
            assert_eq!(actual.reallocations, 0);
        }
        drop(current);
        assert_eq!(pool.reserved(), ORIGINAL);
        drop(output);
        assert_eq!(pool.reserved(), 0);
    }
    for delta in [-1, 1] {
        let (_, malformed) = fixtures::sized_array_fixture(delta);
        let framing = prisena_ocf::inspect(
            &mut std::io::Cursor::new(&malformed.bytes),
            malformed.bytes.len() as u64,
            &prisena_ocf::OcfOpenBudget::default(),
            &mut || Ok(()),
        )
        .unwrap();
        assert_eq!(framing.total_rows, 2);
        assert_eq!(framing.blocks.len(), 1);
        let (mut current, pool) = Current::new();
        let failure = decode(&malformed, &mut current).unwrap_err();
        assert_eq!(failure.partial_values().len(), 0);
        assert!(
            matches!(failure.complete().unwrap().cause(), CompleteCause::Invalid(message)
            if message.contains("declared byte size"))
        );
        assert!(current.value_requests.is_empty());
        let weak = Arc::downgrade(&current.ledger);
        drop(current);
        assert_eq!(pool.reserved(), ORIGINAL);
        assert!(weak.upgrade().is_some());
        drop(failure);
        assert!(weak.upgrade().is_none());
        assert_eq!(pool.reserved(), 0);
    }
}

#[test]
fn malformed_second_physical_ocf_block_keeps_the_completed_first_block_prefix_failure_owned() {
    let mut fixture = fixtures::flushed_boolean_fixture();
    let oracle = Reader::new(fixture.bytes.as_slice())
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(oracle.len(), 66);
    let framing = prisena_ocf::inspect(
        &mut std::io::Cursor::new(&fixture.bytes),
        fixture.bytes.len() as u64,
        &prisena_ocf::OcfOpenBudget::default(),
        &mut || Ok(()),
    )
    .unwrap();
    assert_eq!(framing.blocks.len(), 2);
    assert_eq!(framing.blocks[0].record_count, 64);
    assert_eq!(framing.blocks[1].record_count, 2);
    assert!(framing.blocks[1].offset > framing.blocks[0].sync_offset);
    let (mut current, pool) = Current::new();
    let complete = decode(&fixture, &mut current).unwrap();
    assert_eq!(complete.get().len(), 66);
    for (actual, expected) in complete.get().iter().zip(&oracle) {
        same_value(actual, expected);
    }
    drop(current);
    drop(complete);
    assert_eq!(pool.reserved(), 0);
    let late = framing.blocks[1].payload_offset as usize;
    assert_eq!(fixture.bytes[late], 1);
    fixture.bytes[late] = 2;
    let (mut current, pool) = Current::new();
    let failure = decode(&fixture, &mut current).unwrap_err();
    assert!(matches!(
        failure.complete().unwrap().cause(),
        CompleteCause::Invalid(_)
    ));
    assert_eq!(failure.partial_values().len(), 64);
    assert_eq!(current.value_requests.len(), 1);
    assert_eq!(current.value_requests[0].1.rows, 64);
    for (actual, expected) in failure.partial_values().iter().zip(&oracle[..64]) {
        same_value(actual, expected);
    }
    assert!(
        failure
            .source()
            .unwrap()
            .downcast_ref::<CompleteFailure<StopError, Lease>>()
            .is_some()
    );
    let weak = Arc::downgrade(&current.ledger);
    drop(current);
    assert_eq!(pool.reserved(), ORIGINAL);
    assert!(weak.upgrade().is_some());
    drop(failure);
    assert!(weak.upgrade().is_none());
    assert_eq!(pool.reserved(), 0);
}
